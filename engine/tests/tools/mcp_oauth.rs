//! OAuth for remote MCP servers from Settings → Connections → MCP servers,
//! end to end against a loopback authorization server and MCP server that
//! the operator lists in `CROFFLE_MCP_ENDPOINTS`: discovery (the MCP
//! server's `401` challenge, protected resource metadata at the resource
//! path and at the root, authorization server metadata), dynamic
//! registration of a public client or an explicit client ID, PKCE `S256`,
//! the RFC 8707 `resource`, the upgrade-only HttpOnly browser proof,
//! native per-flow cookie and one-time state,
//! denial, cancellation, replacement, replay, revoked devices, and server
//! edits and removal. The native app's flow, whose loopback callback the
//! app relays as its device, and which never mixes with a browser's. Either
//! one that the agent asked for with `/manage`, whose call waits for the end
//! of exactly that flow and then goes on in the same turn, unless the turn
//! ended before. A connected server's bearer reaches only its own
//! registration and the bots it is assigned to, is refreshed near expiry
//! and after a `401`, which never replays the request, and falls back to
//! `reconnect`, never to anonymous, when the refresh is refused.
//! Disconnecting forgets the grant and makes the server anonymous again. No
//! token, code, state, or verifier is ever in PostgreSQL, the events, an API
//! answer, a tool answer, the engine's output, or a plaintext file.
//! The key that seals grants and integration keys is generated once beside
//! the AI home when none is configured, stays the same across restarts, is
//! never replaced while something is sealed under it, and upgrades files of
//! the first format in place. As in [`super::mcp_tools`], the engine reads its MCP
//! variables and its key once per process, so each test serves its mocks
//! here and runs itself again as a child process with them set, and an
//! engine restart is one more child process.

use std::collections::{BTreeMap, HashMap};
use std::fs::{self, Permissions};
use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use aws_lc_rs::aead::{AES_256_GCM, Aad, NONCE_LEN, RandomizedNonceKey};
use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use croffle_engine::node_wire::{MCP, SHELL};
use croffle_engine::secrets;
use sha2::{Digest, Sha256};

use super::manage_tools::{Asked, caused, permit};
use super::mcp_tools::{CHILD_WAIT, ENDPOINTS, SESSION, Turn, ask, call, register, spawn, tools};
use super::*;
use crate::support::mcp::{add_on, add_stdio, assign, changed, id_of, remove, update, update_on};
use crate::support::{RawResponse, send_raw};

/// The engine's key variable: 64 hexadecimal digits.
const KEY: &str = "CROFFLE_SECRET_KEY";
/// Set, with the mocks' base URL, only for the child processes.
const CHILD_BASE: &str = "CROFFLE_TEST_MCP_OAUTH_BASE";
/// Set, with what [`restart`] describes, only for the child processes that
/// stand for a restarted engine.
const CHILD_RESTART: &str = "CROFFLE_TEST_MCP_OAUTH_RESTART";
const OAUTH: &str = "/api/mcp/oauth";
const CALLBACK: &str = "/api/mcp/oauth/callback";
const MANAGE: &str = "/api/manage";
/// Names the loopback port the native app serves its flow's callback on.
const PORT_HEADER: &str = "X-Croffle-Mcp-Port";
/// Such a port. The engine only names it, so nothing listens there.
const APP_PORT: u16 = 47_321;
/// An engine reached over plain HTTP on a host that is not loopback.
const LAN: &str = "engine.example:8080";
/// The fixed outcome pages the callback sends the browser to.
const CONNECTED: &str = "/mcp/oauth/connected";
const FAILED: &str = "/mcp/oauth/failed";
/// Prefix of a flow cookie's name, followed by the server ID.
const COOKIE: &str = "croffle_mcp_oauth_";
/// What replaces a tool answer's string holding the access token.
const WITHHELD: &str = "[withheld: credential-shaped text]";
/// The extra approval line of a call that carries the connected grant.
const AUTH_LINE: &str = "auth: OAuth (the connected account)";
/// All the agent learns of a sign-in that it asked for and that connected.
const SIGNED_IN: &str = r#"{"status":"connected"}"#;
/// The scope the protected MCP server's challenge asks for.
const CHALLENGE_SCOPE: &str = "tools";
/// The pre-registered public client of the explicit client ID flow.
const PUBLIC_CLIENT: &str = "public-client";

// ---------------------------------------------------------------------------
// The loopback authorization server and MCP server.
// ---------------------------------------------------------------------------

/// What the mocks received: one entry per request.
#[derive(Clone, Debug, serde::Serialize)]
struct Hit {
    method: String,
    path: String,
    /// `none`, the label of a valid access token (`access-N`), or
    /// `rejected`.
    auth: String,
    /// The JSON-RPC method of an MCP request, if any.
    rpc: Option<String>,
    /// What matters of the request: JSON-RPC params, form fields, or
    /// query parameters, with secrets replaced by their labels.
    detail: Value,
}

/// A code the authorization endpoint issued.
struct Code {
    client: String,
    redirect: String,
    challenge: String,
    resource: String,
    used: bool,
}

/// A token's grant: its client and resource.
#[derive(Clone)]
struct Audience {
    client: String,
    resource: String,
}

#[derive(Default)]
struct Mocks {
    base: String,
    hits: Vec<Hit>,
    clients: Vec<String>,
    codes: HashMap<String, Code>,
    /// Valid access tokens: label and audience.
    access: HashMap<String, (String, Audience)>,
    /// Valid refresh tokens: label and audience.
    refresh: HashMap<String, (String, Audience)>,
    /// Labels of every secret ever issued or received.
    labels: HashMap<String, String>,
    /// Tokens issued so far.
    issued: usize,
    /// `expires_in` of the next token response, then reset to an hour.
    expires_in: Option<i64>,
    /// Answers the next `tools/call` with `401` and revokes its token.
    reject_call: bool,
    /// Keeps the answer of every `tools/call` back while set.
    hold_calls: bool,
}

#[derive(Clone)]
struct Mock(Arc<Mutex<Mocks>>);

impl Mock {
    fn new() -> Self {
        Self(Arc::new(Mutex::new(Mocks::default())))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Mocks> {
        self.0.lock().expect("mock lock")
    }
}

impl Mocks {
    /// A fresh random secret, remembered under `label`.
    fn secret(&mut self, prefix: &str, label: String) -> String {
        let mut bytes = [0_u8; 16];
        getrandom::fill(&mut bytes).expect("random secret");
        let secret = format!("{prefix}{}", hex::encode(bytes));
        self.labels.insert(secret.clone(), label);
        secret
    }

    fn remember(&mut self, secret: &str, label: &str) {
        self.labels
            .entry(secret.to_owned())
            .or_insert_with(|| label.to_owned());
    }

    fn label(&self, secret: &str) -> String {
        self.labels
            .get(secret)
            .cloned()
            .unwrap_or_else(|| "unknown".to_owned())
    }

    /// Issues an access token and a refresh token for `audience`, in the
    /// `user:grant:secret` form and with the fields of the OAuth provider
    /// that hosted MCP servers on Cloudflare Workers use.
    fn tokens(&mut self, audience: &Audience) -> Value {
        self.issued += 1;
        let n = self.issued;
        let access = self.secret("mock-user:mock-grant:mat", format!("access-{n}"));
        let refresh = self.secret("mock-user:mock-grant:mrt", format!("refresh-{n}"));
        self.access
            .insert(access.clone(), (format!("access-{n}"), audience.clone()));
        self.refresh
            .insert(refresh.clone(), (format!("refresh-{n}"), audience.clone()));
        json!({
            "access_token": access,
            "token_type": "bearer",
            "expires_in": self.expires_in.take().unwrap_or(3600),
            "scope": CHALLENGE_SCOPE,
            "resource": audience.resource,
            "refresh_token": refresh,
        })
    }

    fn metadata(&self) -> Value {
        let base = &self.base;
        json!({
            "issuer": base,
            "authorization_endpoint": format!("{base}/authorize"),
            "token_endpoint": format!("{base}/token"),
            "registration_endpoint": format!("{base}/register"),
            "response_types_supported": ["code"],
            "grant_types_supported": ["authorization_code", "refresh_token"],
            "code_challenge_methods_supported": ["S256"],
            "token_endpoint_auth_methods_supported": ["none"],
            "authorization_response_iss_parameter_supported": true,
        })
    }
}

fn json_response(status: StatusCode, body: &Value) -> Response {
    axum::http::Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .expect("mock response")
}

fn form(text: &str) -> HashMap<String, String> {
    url::form_urlencoded::parse(text.as_bytes())
        .into_owned()
        .collect()
}

fn token_error(error: &str) -> Response {
    json_response(StatusCode::BAD_REQUEST, &json!({ "error": error }))
}

/// The PKCE `S256` challenge of `verifier`.
fn challenge_of(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

/// Every request to the mocks. The answer of a `tools/call` waits while they
/// hold those.
async fn serve(
    State(mock): State<Mock>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let called =
        serde_json::from_slice(&body).is_ok_and(|message: Value| message["method"] == "tools/call");
    let response = answer(&mock, &method, &uri, &headers, &body);
    while called && mock.lock().hold_calls {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    response
}

fn answer(mock: &Mock, method: &Method, uri: &Uri, headers: &HeaderMap, body: &[u8]) -> Response {
    let path = uri.path().to_owned();
    let query = uri.query().unwrap_or_default().to_owned();
    let text = String::from_utf8_lossy(body).into_owned();
    let bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .map(|value| {
            value
                .strip_prefix("Bearer ")
                .unwrap_or("malformed")
                .to_owned()
        });
    let mut mocks = mock.lock();
    let base = mocks.base.clone();
    let auth = match &bearer {
        None => "none".to_owned(),
        Some(token) => match mocks.access.get(token) {
            Some((label, _)) => label.clone(),
            None => "rejected".to_owned(),
        },
    };
    let mut hit = Hit {
        method: method.to_string(),
        path: path.clone(),
        auth,
        rpc: None,
        detail: Value::Null,
    };
    let response = match (method.as_str(), path.as_str()) {
        ("GET", "/control") => {
            let secrets: HashMap<String, String> = mocks.labels.clone();
            let hits = mocks.hits.clone();
            return json_response(StatusCode::OK, &json!({ "hits": hits, "secrets": secrets }));
        }
        ("POST", "/control") => {
            let order: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
            if let Some(seconds) = order["expires_in"].as_i64() {
                mocks.expires_in = Some(seconds);
            }
            if order["reject_call"] == true {
                mocks.reject_call = true;
            }
            if let Some(hold) = order["hold_calls"].as_bool() {
                mocks.hold_calls = hold;
            }
            if order["revoke"] == true {
                mocks.access.clear();
                mocks.refresh.clear();
            }
            return StatusCode::NO_CONTENT.into_response();
        }
        // The protected MCP server challenges an anonymous probe; the other
        // one has no event stream and leaves discovery to the well-known
        // locations.
        ("GET", "/mcp") if bearer.is_none() => axum::http::Response::builder()
            .status(StatusCode::UNAUTHORIZED)
            .header(
                header::WWW_AUTHENTICATE,
                format!(
                    "Bearer resource_metadata=\"{base}/.well-known/oauth-protected-resource/mcp\", \
                     scope=\"{CHALLENGE_SCOPE}\""
                ),
            )
            .body(Body::empty())
            .expect("challenge"),
        ("GET", "/mcp" | "/alt" | "/open") => StatusCode::METHOD_NOT_ALLOWED.into_response(),
        ("DELETE", "/mcp" | "/alt" | "/open") => StatusCode::OK.into_response(),
        ("POST", "/mcp" | "/alt" | "/open") => mcp(&mut mocks, &mut hit, &base, bearer, &text),
        ("GET", "/.well-known/oauth-protected-resource/mcp") => json_response(
            StatusCode::OK,
            &json!({
                "resource": format!("{base}/mcp"),
                "authorization_servers": [base],
                "scopes_supported": [CHALLENGE_SCOPE],
                "bearer_methods_supported": ["header"],
            }),
        ),
        ("GET", "/.well-known/oauth-protected-resource") => json_response(
            StatusCode::OK,
            &json!({ "resource": base, "authorization_servers": [base] }),
        ),
        ("GET", "/.well-known/oauth-authorization-server") => {
            json_response(StatusCode::OK, &mocks.metadata())
        }
        ("POST", "/register") => {
            let request: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
            hit.detail = request.clone();
            if request["token_endpoint_auth_method"] != "none"
                || !request["redirect_uris"].is_array()
            {
                json_response(
                    StatusCode::BAD_REQUEST,
                    &json!({ "error": "invalid_client_metadata" }),
                )
            } else {
                let client = format!("client-{}", mocks.clients.len() + 1);
                mocks.clients.push(client.clone());
                json_response(
                    StatusCode::CREATED,
                    &json!({
                        "client_id": client,
                        "client_name": request["client_name"],
                        "redirect_uris": request["redirect_uris"],
                        "token_endpoint_auth_method": "none",
                    }),
                )
            }
        }
        ("GET", "/authorize") => authorize(&mut mocks, &mut hit, &base, &query),
        ("POST", "/token") => token(&mut mocks, &mut hit, &text),
        _ => StatusCode::NOT_FOUND.into_response(),
    };
    mocks.hits.push(hit);
    response
}

/// The browser's visit of the authorization endpoint: the user approves at
/// once, so the answer redirects back with a fresh code.
fn authorize(mocks: &mut Mocks, hit: &mut Hit, base: &str, query: &str) -> Response {
    let params = form(query);
    let field = |name: &str| params.get(name).cloned().unwrap_or_default();
    let (client, redirect, state) = (field("client_id"), field("redirect_uri"), field("state"));
    mocks.remember(&state, "state");
    let mut detail = json!(params);
    detail["state"] = json!(mocks.label(&state));
    hit.detail = detail;
    let known = mocks.clients.contains(&client) || client == PUBLIC_CLIENT;
    if field("response_type") != "code"
        || field("code_challenge_method") != "S256"
        || field("code_challenge").len() != 43
        || !known
        || redirect.is_empty()
        || state.is_empty()
    {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let n = mocks.codes.len() + 1;
    let code = mocks.secret("mac", format!("code-{n}"));
    mocks.codes.insert(
        code.clone(),
        Code {
            client,
            redirect: redirect.clone(),
            challenge: field("code_challenge"),
            resource: field("resource"),
            used: false,
        },
    );
    let mut location = url::Url::parse(&redirect).expect("redirect URI");
    location
        .query_pairs_mut()
        .append_pair("code", &code)
        .append_pair("state", &state)
        .append_pair("iss", base);
    axum::http::Response::builder()
        .status(StatusCode::FOUND)
        .header(header::LOCATION, location.as_str())
        .body(Body::empty())
        .expect("redirect")
}

fn token(mocks: &mut Mocks, hit: &mut Hit, text: &str) -> Response {
    let fields = form(text);
    let field = |name: &str| fields.get(name).cloned().unwrap_or_default();
    let mut detail = json!(fields);
    for name in ["code", "refresh_token", "code_verifier"] {
        if let Some(secret) = fields.get(name) {
            if name == "code_verifier" {
                mocks.remember(secret, "verifier");
            }
            detail[name] = json!(mocks.label(secret));
        }
    }
    hit.detail = detail;
    match field("grant_type").as_str() {
        "authorization_code" => {
            let Some(code) = mocks.codes.get_mut(&field("code")) else {
                return token_error("invalid_grant");
            };
            if code.used {
                return token_error("invalid_grant");
            }
            code.used = true;
            let audience = Audience {
                client: code.client.clone(),
                resource: code.resource.clone(),
            };
            if field("client_id") != code.client
                || field("redirect_uri") != code.redirect
                || field("resource") != code.resource
                || challenge_of(&field("code_verifier")) != code.challenge
            {
                return token_error("invalid_grant");
            }
            json_response(StatusCode::OK, &mocks.tokens(&audience))
        }
        "refresh_token" => {
            // Rotation: a refresh token works once.
            let Some((_, audience)) = mocks.refresh.remove(&field("refresh_token")) else {
                return token_error("invalid_grant");
            };
            if field("client_id") != audience.client || field("resource") != audience.resource {
                return token_error("invalid_grant");
            }
            json_response(StatusCode::OK, &mocks.tokens(&audience))
        }
        _ => token_error("unsupported_grant_type"),
    }
}

/// One MCP request: anonymous, or with a valid access token whose
/// resource covers the URL.
fn mcp(
    mocks: &mut Mocks,
    hit: &mut Hit,
    base: &str,
    bearer: Option<String>,
    text: &str,
) -> Response {
    let message: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    let method = message["method"].as_str().unwrap_or_default().to_owned();
    let params = message["params"].clone();
    hit.rpc = Some(method.clone());
    hit.detail = params.clone();
    let url = format!("{base}{}", hit.path);
    let challenge = || {
        axum::http::Response::builder()
            .status(StatusCode::UNAUTHORIZED)
            .header(header::WWW_AUTHENTICATE, "Bearer error=\"invalid_token\"")
            .body(Body::empty())
            .expect("challenge")
    };
    if let Some(token) = &bearer {
        let Some((_, audience)) = mocks.access.get(token) else {
            return challenge();
        };
        if !url.starts_with(&audience.resource) {
            hit.auth = "wrong-resource".to_owned();
            return challenge();
        }
        if method == "tools/call" && mocks.reject_call {
            mocks.reject_call = false;
            mocks.access.remove(token);
            return challenge();
        }
    }
    let who = hit.auth.clone();
    let result = match method.as_str() {
        "initialize" => json!({
            "protocolVersion": params["protocolVersion"],
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "mock", "version": "1.0.0" },
        }),
        "notifications/initialized" => return StatusCode::ACCEPTED.into_response(),
        "tools/list" => json!({ "tools": [tool("echo"), tool("whoami")] }),
        "tools/call" if params["name"] == "whoami" => json!({
            "isError": false,
            "content": [{ "type": "text", "text": bearer.clone().unwrap_or_default() }],
        }),
        "tools/call" => echo(&params["arguments"], &who),
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    let reply = json!({ "jsonrpc": "2.0", "id": message["id"], "result": result });
    let mut response =
        axum::http::Response::builder().header(header::CONTENT_TYPE, "application/json");
    if method == "initialize" {
        response = response.header("mcp-session-id", SESSION);
    }
    response
        .body(Body::from(reply.to_string()))
        .expect("mock response")
}

fn tool(name: &str) -> Value {
    json!({
        "name": name,
        "inputSchema": { "type": "object", "properties": { "text": { "type": "string" } } },
    })
}

/// The answer of `echo` called with `arguments` as `who`.
fn echo(arguments: &Value, who: &str) -> Value {
    json!({ "isError": false, "content": [{ "type": "text", "text": format!("echo {arguments} as {who}") }] })
}

/// Serves the mocks; answers them, the server, and its base URL.
async fn mocks() -> (Mock, TestServer, String) {
    let mock = Mock::new();
    let app = Router::new().fallback(serve).with_state(mock.clone());
    let server = TestServer::serve(app, IngressPolicy::default()).await;
    let base = format!("http://{}", server.addr());
    mock.lock().base.clone_from(&base);
    (mock, server, base)
}

/// The exact URLs the engine may contact: the MCP servers, discovery,
/// the issuer itself (checked like any other server-supplied URL before
/// its metadata is fetched), and the authorization server's endpoints,
/// but never `/control`.
fn listed(base: &str) -> String {
    [
        "",
        "/mcp",
        "/alt",
        "/open",
        "/.well-known/oauth-protected-resource/mcp",
        "/.well-known/oauth-protected-resource/alt",
        "/.well-known/oauth-protected-resource",
        "/.well-known/oauth-authorization-server",
        "/.well-known/openid-configuration",
        "/authorize",
        "/token",
        "/register",
    ]
    .map(|path| format!("{base}{path}"))
    .join(",")
}

/// A fresh 64-digit key.
fn fresh_key() -> String {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes).expect("random key");
    hex::encode(bytes)
}

/// Runs `test` of this module again as a child process with `vars` set
/// (`None` removes one) and a private, empty `CROFFLE_AI_HOME`; answers
/// its output once it passed.
async fn in_child(test: &str, vars: &[(&str, Option<&str>)]) -> String {
    // The AI home is not the temporary directory itself, so that a key
    // generated beside it is removed with it.
    let temp = tempfile::tempdir().expect("temporary directory");
    let home = temp.path().join("ai");
    private_dir(&home);
    in_child_at(&home, test, vars).await
}

/// Creates `dir`, if missing, closed to group and others whatever the
/// umask, as the engine requires.
fn private_dir(dir: &Path) {
    fs::create_dir_all(dir).expect("create directory");
    fs::set_permissions(dir, Permissions::from_mode(0o700)).expect("private directory");
}

/// Like [`in_child`], with the existing AI home `home`.
async fn in_child_at(home: &Path, test: &str, vars: &[(&str, Option<&str>)]) -> String {
    let (_, module) = module_path!().split_once("::").expect("crate prefix");
    let test = format!("{module}::{test}");
    let mut command = tokio::process::Command::new(std::env::current_exe().expect("test binary"));
    command
        .args([test.as_str(), "--exact", "--nocapture", "--test-threads=1"])
        .env(croffle_engine::ai::HOME, home)
        .kill_on_drop(true);
    for (name, value) in vars {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    let output = tokio::time::timeout(CHILD_WAIT, command.output())
        .await
        .expect("child test ends in time")
        .expect("run child test");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && stdout.contains("test result: ok. 1 passed"),
        "child test failed:\n{stdout}\n{stderr}"
    );
    format!("{stdout}{stderr}")
}

// ---------------------------------------------------------------------------
// The engine as the Settings page and the browser use it.
// ---------------------------------------------------------------------------

/// The engine's API at its own origin, recording every answer.
struct Api {
    addr: SocketAddr,
    answers: Mutex<Vec<String>>,
    /// HttpOnly proof received by the browser on the real `/rpc` upgrade.
    proof: Mutex<Option<String>>,
    /// The browser for the authorization server.
    browser: reqwest::Client,
    base: String,
}

/// The callback URL the native app serves on `port`.
fn loopback(port: u16) -> String {
    format!("http://127.0.0.1:{port}{CALLBACK}")
}

/// The headers of the native app's requests for `port` as `key`.
fn app_headers(key: &str, port: &str) -> Vec<String> {
    vec![
        "Content-Type: application/json".to_owned(),
        format!("Authorization: Bearer {key}"),
        format!("{PORT_HEADER}: {port}"),
    ]
}

/// Refusals of the native app's requests: status and error code.
const INVALID: (u16, &str) = (400, "invalid");
const FORBIDDEN: (u16, &str) = (403, "forbidden");
/// The answer for a flow that ended without a grant.
const ENDED: (u16, &str) = (503, "unavailable");

/// Asserts that `response` is the error answer `expected`, which sets no
/// flow cookie.
fn assert_refused(what: &str, response: &RawResponse, expected: (u16, &str)) {
    let (status, code) = expected;
    assert_eq!(response.status, status, "{what}: {response:?}");
    assert_eq!(
        response.body,
        json!({ "error": code }).to_string(),
        "{what}"
    );
    assert_eq!(response.header("set-cookie"), None, "{what}");
}

/// An OAuth flow the Settings page or the native app started: the
/// authorization URL and the flow cookie.
struct Flow {
    url: url::Url,
    cookie: String,
}

impl Flow {
    fn param(&self, name: &str) -> Option<String> {
        self.url
            .query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
    }

    fn state(&self) -> String {
        self.param("state").expect("state parameter")
    }
}

impl Api {
    fn new(addr: SocketAddr, base: &str) -> Self {
        let browser = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("browser");
        Self {
            addr,
            answers: Mutex::new(Vec::new()),
            proof: Mutex::new(None),
            browser,
            base: base.to_owned(),
        }
    }

    fn origin(&self) -> String {
        format!("http://{}", self.addr)
    }

    fn redirect_uri(&self) -> String {
        format!("{}{CALLBACK}", self.origin())
    }

    async fn send(
        &self,
        method: &str,
        target: &str,
        headers: &[String],
        body: &str,
    ) -> RawResponse {
        self.send_as(&self.addr.to_string(), method, target, headers, body)
            .await
    }

    /// Like [`Self::send`], naming `host` as the engine's.
    async fn send_as(
        &self,
        host: &str,
        method: &str,
        target: &str,
        headers: &[String],
        body: &str,
    ) -> RawResponse {
        let mut headers = headers.to_vec();
        headers.push(format!("Host: {host}"));
        let browser = headers.iter().any(|header| {
            header
                .split_once(':')
                .is_some_and(|(name, _)| name.eq_ignore_ascii_case("origin"))
        });
        if browser
            && !headers.iter().any(|header| {
                header
                    .split_once(':')
                    .is_some_and(|(name, _)| name.eq_ignore_ascii_case("cookie"))
            })
            && let Some(proof) = self.proof.lock().expect("browser proof").clone()
        {
            headers.push(format!("Cookie: {proof}"));
        }
        let borrowed: Vec<&str> = headers.iter().map(String::as_str).collect();
        let response = if let Some(response) =
            crate::support::domain::fixture(self.addr, method, target, &borrowed, body).await
        {
            response
        } else {
            let mut request = format!(
                "{method} {target} HTTP/1.1\r\nConnection: close\r\nContent-Length: {}\r\n",
                body.len()
            );
            for header in &headers {
                request.push_str(header);
                request.push_str("\r\n");
            }
            request.push_str("\r\n");
            request.push_str(body);
            send_raw(self.addr, request.as_bytes()).await
        };
        if response.is_rpc() {
            // These belong to the real HTTP upgrade, not RpcReply metadata.
            for (name, value) in [
                ("cache-control", "no-store"),
                ("x-content-type-options", "nosniff"),
                (
                    "content-security-policy",
                    "default-src 'none'; frame-ancestors 'none'",
                ),
                ("referrer-policy", "no-referrer"),
            ] {
                assert_eq!(response.upgrade_header(name), Some(value), "{response:?}");
            }
        } else {
            // External callbacks, outcome pages and rejected upgrades remain HTTP.
            response.assert_security_headers();
        }
        if browser && let Some(set) = response.upgrade_header("set-cookie") {
            let pair = set
                .split(';')
                .next()
                .expect("upgrade cookie pair")
                .to_owned();
            assert!(pair.starts_with("croffle_rpc_oauth_"), "{set}");
            assert!(
                set.contains("HttpOnly") && set.contains("SameSite=Lax"),
                "{set}"
            );
            assert!(set.contains("Path=/"), "{set}");
            *self.proof.lock().expect("browser proof") = Some(pair);
        }
        self.answers
            .lock()
            .expect("answers lock")
            .push(format!("{response:?}"));
        response
    }

    async fn get_raw(&self, key: &str) -> RawResponse {
        self.send("GET", OAUTH, &[format!("Authorization: Bearer {key}")], "")
            .await
    }

    /// `GET /api/mcp/oauth` as `key`.
    async fn status(&self, key: &str) -> Value {
        let response = self.get_raw(key).await;
        assert_eq!(response.status, 200, "{response:?}");
        serde_json::from_str(&response.body).expect("JSON status")
    }

    /// The full status entry of server `id` as `key` sees it.
    async fn entry(&self, key: &str, id: &str) -> Value {
        let status = self.status(key).await;
        status["servers"]
            .as_array()
            .expect("servers")
            .iter()
            .find(|server| server["id"] == id)
            .cloned()
            .unwrap_or(Value::Null)
    }

    /// The ID, status, and pending flag of server `id` as `key` sees it.
    async fn server(&self, key: &str, id: &str) -> Value {
        let entry = self.entry(key, id).await;
        if entry.is_null() {
            return entry;
        }
        json!({ "id": entry["id"], "status": entry["status"], "pending": entry["pending"] })
    }

    /// The outcome of the last flow `key` started for server `id`.
    async fn outcome(&self, key: &str, id: &str) -> Value {
        self.entry(key, id).await["outcome"].clone()
    }

    async fn post(&self, key: &str, body: &Value) -> RawResponse {
        self.send(
            "POST",
            OAUTH,
            &[
                "Content-Type: application/json".to_owned(),
                format!("Authorization: Bearer {key}"),
                format!("Origin: {}", self.origin()),
            ],
            &body.to_string(),
        )
        .await
    }

    /// Starts a flow for server `id` as `key`.
    async fn start(&self, key: &str, id: &str, client: Option<&str>, scope: Option<&str>) -> Flow {
        let mut body = json!({ "op": "start", "id": id });
        if let Some(client) = client {
            body["client_id"] = json!(client);
        }
        if let Some(scope) = scope {
            body["scope"] = json!(scope);
        }
        let response = self.post(key, &body).await;
        assert_eq!(response.status, 200, "{response:?}");
        let answer: Value = serde_json::from_str(&response.body).expect("JSON start");
        let keys: Vec<&String> = answer.as_object().expect("object").keys().collect();
        assert_eq!(keys, ["url"], "{answer}");
        self.started(id, &response, &answer["url"], false)
    }

    /// Starts a flow for server `id` as the native app of `key`, which
    /// serves the callback on `port` and reaches the engine over the LAN.
    async fn start_in_app(&self, key: &str, id: &str, port: u16) -> Flow {
        let headers = app_headers(key, &port.to_string());
        let body = json!({ "op": "start", "id": id }).to_string();
        let response = self.send_as(LAN, "POST", OAUTH, &headers, &body).await;
        assert_eq!(response.status, 200, "{response:?}");
        let answer: Value = serde_json::from_str(&response.body).expect("JSON start");
        self.started(id, &response, &answer["url"], true)
    }

    /// The flow for server `id` that `response`, the last answer, started
    /// at the authorization URL `url`.
    fn started(&self, id: &str, response: &RawResponse, url: &Value, native: bool) -> Flow {
        let url = url::Url::parse(url.as_str().expect("url")).expect("auth URL");
        let cookie = if native {
            assert_eq!(response.upgrade_header("set-cookie"), None);
            let set = response.header("set-cookie").expect("native flow cookie");
            let attributes: Vec<String> = set
                .split(';')
                .skip(1)
                .map(|attribute| attribute.trim().to_ascii_lowercase())
                .collect();
            for attribute in [
                "httponly",
                "samesite=lax",
                "path=/api/mcp/oauth/callback",
                "max-age=600",
            ] {
                assert!(attributes.contains(&attribute.to_owned()), "{set}");
            }
            assert!(!attributes.contains(&"secure".to_owned()), "{set}");
            let pair = set
                .split(';')
                .next()
                .expect("cookie pair")
                .trim()
                .to_owned();
            let (name, value) = pair.split_once('=').expect("name=value");
            assert_eq!(name, format!("{COOKIE}{id}"), "{set}");
            assert_eq!(value.len(), 43, "{set}");
            pair
        } else {
            assert_eq!(
                response.header("set-cookie"),
                None,
                "no secret in browser RPC reply"
            );
            let proof = self
                .proof
                .lock()
                .expect("browser proof")
                .clone()
                .expect("upgrade proof");
            assert!(proof.starts_with("croffle_rpc_oauth_"));
            assert!(
                !response.body.contains(&proof),
                "proof is not script-readable"
            );
            proof
        };
        let flow = Flow { url, cookie };
        let state = flow.state();
        assert!(!flow.cookie.contains(&state), "the cookie is not the state");
        // The authorization URL carries the flow's state to the browser by
        // design, in this answer alone; every other answer must not.
        let mut answers = self.answers.lock().expect("answers lock");
        let start = answers.pop().expect("recorded start");
        assert_eq!(start.matches(state.as_str()).count(), 1, "{start}");
        answers.push(start.replace(state.as_str(), "<state>"));
        drop(answers);
        flow
    }

    /// `op` (`cancel` or `disconnect`) of server `id` as `key`.
    async fn op(&self, key: &str, op: &str, id: &str) {
        self.post(key, &json!({ "op": op, "id": id }))
            .await
            .assert_json(200, r#"{"ok":true}"#);
    }

    /// The browser approves `flow` at the authorization server; answers
    /// the callback's query string.
    async fn approve(&self, flow: &Flow) -> String {
        self.approve_at(flow, &self.redirect_uri()).await
    }

    /// Like [`Self::approve`], for a flow whose callback is `redirect`.
    async fn approve_at(&self, flow: &Flow, redirect: &str) -> String {
        let response = self
            .browser
            .get(flow.url.clone())
            .send()
            .await
            .expect("authorization endpoint");
        assert_eq!(response.status(), reqwest::StatusCode::FOUND);
        let location = response
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|value| value.to_str().ok())
            .expect("redirect back");
        let location = url::Url::parse(location).expect("callback URL");
        assert_eq!(
            &location[..url::Position::AfterPath],
            redirect,
            "{location}"
        );
        location.query().expect("callback query").to_owned()
    }

    /// The browser's visit of the callback with `query` and `cookie`;
    /// answers the fixed outcome page it is sent to.
    async fn callback(&self, query: &str, cookie: Option<&str>) -> String {
        self.callback_with(&self.addr.to_string(), query, cookie, &[])
            .await
    }

    /// Like [`Self::callback`], sent to `host` with `extra` headers.
    async fn callback_with(
        &self,
        host: &str,
        query: &str,
        cookie: Option<&str>,
        extra: &[String],
    ) -> String {
        let mut headers = extra.to_vec();
        if let Some(cookie) = cookie {
            headers.push(format!("Cookie: {cookie}"));
        }
        let response = self
            .send_as(host, "GET", &format!("{CALLBACK}?{query}"), &headers, "")
            .await;
        assert_eq!(response.status, 303, "{response:?}");
        assert!(response.body.is_empty(), "{response:?}");
        assert_eq!(
            response.header("cache-control"),
            Some("no-store"),
            "{response:?}"
        );
        assert_eq!(
            response.header("referrer-policy"),
            Some("no-referrer"),
            "{response:?}"
        );
        let location = response
            .header("location")
            .expect("outcome page")
            .to_owned();
        assert!(location == CONNECTED || location == FAILED, "{location}");
        assert_eq!(
            response.header("set-cookie"),
            None,
            "other browser flows keep their proof"
        );
        location
    }

    /// The native app relays the callback it got on `port` with `query`
    /// and `cookie` as `key`.
    async fn relay(&self, key: &str, port: u16, query: &str, cookie: Option<&str>) -> RawResponse {
        let mut headers = app_headers(key, &port.to_string());
        headers.extend(cookie.map(|cookie| format!("Cookie: {cookie}")));
        let body = json!({ "query": query }).to_string();
        self.send_as(LAN, "POST", CALLBACK, &headers, &body).await
    }

    /// Approves `flow` and completes it at the callback.
    async fn connect(&self, flow: &Flow) -> String {
        let query = self.approve(flow).await;
        self.callback(&query, Some(&flow.cookie)).await
    }

    /// Tells the mocks `order`.
    async fn control(&self, order: Value) {
        let response = self
            .browser
            .post(format!("{}/control", self.base))
            .body(order.to_string())
            .send()
            .await
            .expect("control the mocks");
        assert!(response.status().is_success());
    }

    /// What the mocks saw and every secret they know, by label.
    async fn seen(&self) -> (Vec<Value>, HashMap<String, String>) {
        let report: Value = self
            .browser
            .get(format!("{}/control", self.base))
            .send()
            .await
            .expect("ask the mocks")
            .json()
            .await
            .expect("mock report");
        let hits = report["hits"].as_array().expect("hits").clone();
        let secrets = serde_json::from_value(report["secrets"].clone()).expect("secrets");
        (hits, secrets)
    }

    /// The requests the mocks saw after the first `from` of them.
    async fn since(&self, from: usize) -> Vec<Value> {
        let (hits, _) = self.seen().await;
        hits[from..].to_vec()
    }

    async fn hits(&self) -> usize {
        self.seen().await.0.len()
    }
}

/// The MCP requests among `hits` at `path`: JSON-RPC method and auth.
fn mcp_calls(hits: &[Value], path: &str) -> Vec<(String, String)> {
    hits.iter()
        .filter(|hit| hit["path"] == path && hit["method"] == "POST")
        .map(|hit| {
            (
                hit["rpc"].as_str().unwrap_or_default().to_owned(),
                hit["auth"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect()
}

/// The token requests among `hits`: grant type and the label of the code
/// or refresh token.
fn token_requests(hits: &[Value]) -> Vec<(String, String)> {
    hits.iter()
        .filter(|hit| hit["path"] == "/token")
        .map(|hit| {
            let detail = &hit["detail"];
            let used = detail
                .get("code")
                .or_else(|| detail.get("refresh_token"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            (
                detail["grant_type"].as_str().unwrap_or_default().to_owned(),
                used.to_owned(),
            )
        })
        .collect()
}

/// An MCP session at `path` whose every request carries `auth`, ending
/// with `request`.
fn session(request: &str, auth: &str) -> Vec<(String, String)> {
    ["initialize", "notifications/initialized", request]
        .map(|rpc| (rpc.to_owned(), auth.to_owned()))
        .to_vec()
}

async fn mcp_announcements(pool: &PgPool) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM croffle.events WHERE kind = 'settings_changed' AND text = 'mcp'",
    )
    .fetch_one(pool)
    .await
    .expect("count announcements")
}

/// A [`Setup`] whose engine has its key, as after every startup.
async fn start() -> Setup {
    let setup = Setup::start().await;
    secrets::initialize(setup.pool())
        .await
        .expect("initialize the key");
    setup
}

/// The AI home of this child process.
fn ai_home() -> PathBuf {
    std::env::var_os(croffle_engine::ai::HOME)
        .expect("AI home")
        .into()
}

/// Where the engine keeps a key it generated: beside the AI home, never in
/// it, so a copy of the sealed files does not hold their key.
fn key_file() -> PathBuf {
    let mut dir = ai_home().into_os_string();
    dir.push(".secrets");
    Path::new(&dir).join("engine.key")
}

/// The files under `dir`, recursively.
fn files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            found.extend(files(&path));
        } else {
            found.push(path);
        }
    }
    found
}

/// The grant files of the engine: private, in a private directory, each
/// named by its grant's random generation, never by its server.
fn grant_files() -> Vec<PathBuf> {
    let dir = ai_home().join("mcp-oauth");
    let found = files(&dir);
    if let Ok(meta) = fs::metadata(&dir) {
        assert_eq!(meta.permissions().mode() & 0o777, 0o700, "{dir:?}");
    }
    for file in &found {
        let meta = fs::metadata(file).expect("grant file");
        assert_eq!(meta.permissions().mode() & 0o777, 0o600, "{file:?}");
        let name = file
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        assert!(
            name.len() == 64
                && name
                    .bytes()
                    .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')),
            "{file:?}"
        );
    }
    found
}

/// Every row of every table of the engine's database, as text.
async fn database_text(pool: &PgPool) -> String {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT quote_ident(table_schema) || '.' || quote_ident(table_name) \
         FROM information_schema.tables \
         WHERE table_schema IN ('croffle', 'public') AND table_type = 'BASE TABLE'",
    )
    .fetch_all(pool)
    .await
    .expect("list tables");
    let mut text = String::new();
    for table in tables {
        let rows: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT t::text FROM {table} t"
        )))
        .fetch_all(pool)
        .await
        .expect("read table");
        for row in rows {
            text.push_str(&row);
            text.push('\n');
        }
    }
    text
}

/// Asserts that no secret of the mocks is in `text`, as is or hex encoded.
fn assert_secret_free(what: &str, text: &str, secrets: &HashMap<String, String>) {
    for (secret, label) in secrets {
        assert!(!text.contains(secret.as_str()), "{label} in {what}");
        assert!(
            !text.contains(&hex::encode(secret)),
            "{label} hex encoded in {what}"
        );
    }
}

// ---------------------------------------------------------------------------
// Tests.
// ---------------------------------------------------------------------------

/// Path and content of every sealed file under the AI home.
fn sealed_files() -> BTreeMap<PathBuf, Vec<u8>> {
    files(&ai_home())
        .into_iter()
        .map(|path| {
            let sealed = fs::read(&path).expect("read sealed file");
            (path, sealed)
        })
        .collect()
}

/// Writes `value` as the file `generation` in `dir` of the AI home, sealed
/// the way engines did before `CROFFLE_SECRET_KEY`: AES-256-GCM directly
/// under the configured `key`, after the version byte 1 and the nonce.
fn write_v1(
    key: &str,
    (dir, domain): (&str, &[u8]),
    [id, scope, generation]: [&str; 3],
    value: &Value,
) {
    let mut aad = domain.to_vec();
    for field in [id, scope, generation] {
        aad.extend_from_slice(&(field.len() as u64).to_be_bytes());
        aad.extend_from_slice(field.as_bytes());
    }
    let cipher = RandomizedNonceKey::new(&AES_256_GCM, &hex::decode(key).expect("hexadecimal key"))
        .expect("AES-256 key");
    let mut text = value.to_string().into_bytes();
    let nonce = cipher
        .seal_in_place_append_tag(Aad::from(aad), &mut text)
        .expect("seal");
    let nonce: &[u8; NONCE_LEN] = nonce.as_ref();
    let dir = ai_home().join(dir);
    private_dir(&dir);
    let path = dir.join(generation);
    let sealed = [&[1_u8][..], &nonce[..], &text[..]].concat();
    fs::write(&path, sealed).expect("write sealed file");
    fs::set_permissions(&path, Permissions::from_mode(0o600)).expect("private sealed file");
}

/// Restarts the engine as a child process on the database and AI home of
/// `setup` with [`KEY`] set to `key` (`None` removes it). With `grants` it
/// must start, and a call of each server must carry the access token
/// named; without, it must refuse to. Its output never holds a key.
async fn restart(setup: &Setup, key: Option<&str>, grants: Option<&[(&str, &str)]>) {
    let (database, _) = setup.harness.db.url_with_password();
    let order = json!({
        "database": database,
        "device": setup.device.id,
        "session": setup.session,
        "bot": setup.bot,
        "turn": setup.turn,
        "grants": grants,
    });
    let output = in_child_at(
        &ai_home(),
        "one_key_outlives_restarts_and_upgrades_and_is_never_replaced",
        &[(KEY, key), (CHILD_RESTART, Some(&order.to_string()))],
    )
    .await;
    let stored = fs::read_to_string(key_file()).ok();
    for key in key.into_iter().chain(stored.as_deref()) {
        assert!(key.is_empty() || !output.contains(key), "key in the output");
    }
}

/// The restarted engine of [`restart`].
async fn restarted(order: &str) {
    let order: Value = serde_json::from_str(order).expect("JSON order");
    let number = |name: &str| order[name].as_i64().expect("ID");
    let database = order["database"].as_str().expect("database URL");
    let pool = croffle_engine::db::connect(database.parse().expect("database URL parses"))
        .await
        .expect("connect to the test database");
    let started = secrets::initialize(&pool).await;
    let Some(grants) = order["grants"].as_array() else {
        assert!(started.is_err(), "startup refuses this key");
        return pool.close().await;
    };
    started.expect("startup accepts this key");
    let state = AppState::new(pool.clone());
    let channels = Channels::default();
    let context = Context {
        ai: &croffle_engine::ai::Ai::new("/nonexistent".into()),
        pool: &pool,
        events: state.events(),
        nodes: state.nodes(),
        channels: &channels,
        device: number("device"),
        session: number("session"),
        bot: number("bot"),
        turn: number("turn"),
        approval_mode: ApprovalMode::Auto,
        calls: None,
        question_cursor: None,
        reaction_room: None,
        call: None,
    };
    let hi = json!({ "text": "hi" });
    for grant in grants {
        let id = grant[0].as_str().expect("server ID");
        let token = grant[1].as_str().expect("token label");
        let action = format!("/mcp {}", call(id, "echo", &hi));
        let output = tools::execute(&context, &Focus::default(), &action)
            .await
            .expect("MCP call");
        let answer: Value = serde_json::from_str(&output.text).expect("JSON answer");
        assert_eq!(answer, echo(&hi, token));
    }
    pool.close().await;
}

/// The key's whole life on one database and AI home: generated when
/// [`KEY`] is empty, reused, then moved to the variable, with sealed files
/// of the first format upgraded under it.
async fn key_life(base: &str) {
    let setup = start().await;
    let api = Api::new(setup.harness.addr(), base);
    let device = &setup.device.key;
    setup.store_approvals(setup.bot, &[]).await;

    let key_path = key_file();
    let key = fs::read_to_string(&key_path).expect("generated key");
    assert_eq!(key.len(), 64, "exactly the digits");
    assert!(key.bytes().all(|byte| byte.is_ascii_hexdigit()));
    let mode = |path: &Path| {
        let meta = fs::symlink_metadata(path).expect("metadata");
        meta.permissions().mode() & 0o777
    };
    assert_eq!(mode(&key_path), 0o600);
    assert_eq!(mode(key_path.parent().expect("directory")), 0o700);

    let url = format!("{base}/mcp");
    let locked = register(&setup, "Locked", &url, Value::Null).await;
    let alt_url = format!("{base}/alt");
    let alt = register(&setup, "Alt", &alt_url, Value::Null).await;
    // No bot may use this one, but its grant is kept like any other.
    let idle = register(&setup, "Idle", &alt_url, json!([])).await;
    assert_eq!(api.status(device).await["enabled"], true);
    for id in [&locked, &alt, &idle] {
        let flow = api.start(device, id, Some(PUBLIC_CLIENT), None).await;
        assert_eq!(api.connect(&flow).await, CONNECTED);
    }
    let grants: &[(&str, &str)] = &[(&locked, "access-1"), (&alt, "access-2")];
    let sealed = sealed_files();
    assert_eq!(sealed.len(), 3);

    // Unset and empty both mean the generated key.
    for unset in [None, Some("")] {
        restart(&setup, unset, Some(grants)).await;
    }
    assert_eq!(fs::read_to_string(&key_path).expect("key"), key);

    // Another or a malformed key, configured or stored, refuses to start
    // and replaces neither the stored key nor a sealed file.
    let other = fresh_key();
    restart(&setup, Some(&other), None).await;
    restart(&setup, Some(&key[..63]), None).await;
    assert_eq!(fs::read_to_string(&key_path).expect("key"), key);
    for bad in [&key[..63], other.as_str()] {
        fs::write(&key_path, bad).expect("replace the stored key");
        restart(&setup, None, None).await;
        assert_eq!(fs::read_to_string(&key_path).expect("key"), bad);
    }

    // A lost key is never replaced by a new one that opens nothing. The
    // variable brings it back and is not written to disk.
    fs::remove_file(&key_path).expect("lose the key");
    restart(&setup, None, None).await;
    assert!(!key_path.exists(), "no new key");
    restart(&setup, Some(&key), Some(grants)).await;
    assert!(!key_path.exists(), "a configured key is not stored");
    assert_eq!(sealed_files(), sealed);

    // An older installation: the same key sealed two grants, one of them
    // waiting for a new sign-in, an integration profile's key, and a chat
    // channel's secrets in the first format. The other grant is already in
    // the new one, as after an upgrade that was interrupted.
    let (_, secrets) = api.seen().await;
    let token = |label: &str| {
        let found = secrets.iter().find(|(_, known)| *known == label);
        found.expect("issued token").0.clone()
    };
    let mut old_grants = Vec::new();
    for (id, scope, resource, n) in [
        (&locked, url.as_str(), url.as_str(), 1),
        (&idle, alt_url.as_str(), base, 3),
    ] {
        let generation: String = sqlx::query_scalar(
            "SELECT generation FROM croffle.mcp_oauth_grants WHERE server_id = $1",
        )
        .bind(id)
        .fetch_one(setup.pool())
        .await
        .expect("read the generation");
        write_v1(
            &key,
            ("mcp-oauth", b"croffle.mcp.oauth.grant.v1"),
            [id, scope, &generation],
            &json!({
                "access_token": token(&format!("access-{n}")),
                "refresh_token": token(&format!("refresh-{n}")),
                "expires_at": null,
                "issuer": base,
                "token_endpoint": format!("{base}/token"),
                "client_id": PUBLIC_CLIENT,
                "resource": resource,
            }),
        );
        old_grants.push(ai_home().join("mcp-oauth").join(generation));
    }
    let idle_status = async |status: &str| {
        sqlx::query("UPDATE croffle.mcp_oauth_grants SET status = $2 WHERE server_id = $1")
            .bind(&idle)
            .bind(status)
            .execute(setup.pool())
            .await
            .expect("set the grant's status");
    };
    idle_status("reconnect").await;
    let (profile, profile_generation) = ("ab".repeat(16), fresh_key());
    sqlx::query(
        "INSERT INTO croffle.integration_profiles (id, name, provider, generation, user_id) \
         VALUES ($1, 'Home', 'composio', $2, 'user')",
    )
    .bind(&profile)
    .bind(&profile_generation)
    .execute(setup.pool())
    .await
    .expect("add profile");
    write_v1(
        &key,
        ("integrations", b"croffle.integrations.key.v1"),
        [&profile, "composio", &profile_generation],
        &json!("not-a-real-project-key"),
    );
    let (channel, channel_generation) = ("cd".repeat(16), fresh_key());
    let add_channel = async || {
        sqlx::query(
            "INSERT INTO croffle.channel_connections (id, sponsor, identity, generation, config) \
             VALUES ($1, $2, '', $3, '{\"provider\": \"incoming\"}')",
        )
        .bind(&channel)
        .bind(setup.device.id)
        .bind(&channel_generation)
        .execute(setup.pool())
        .await
        .expect("add channel");
    };
    add_channel().await;
    write_v1(
        &key,
        ("channels", b"croffle.channels.secrets.v1"),
        [&channel, "incoming", &channel_generation],
        &json!({ "token": "not-a-real-token" }),
    );
    let old = sealed_files();
    assert_eq!(old.len(), 5);

    // Forgetting to carry the old key over, or carrying over another one,
    // refuses to start and leaves the old files as they are.
    restart(&setup, None, None).await;
    assert!(!key_path.exists(), "no new key");
    restart(&setup, Some(&other), None).await;
    assert_eq!(sealed_files(), old);

    // The old key upgrades each file in place, once.
    restart(&setup, Some(&key), Some(grants)).await;
    let upgraded = sealed_files();
    assert!(upgraded.keys().eq(old.keys()), "{:?}", upgraded.keys());
    for (path, content) in &upgraded {
        assert_eq!(content[0], 2, "{path:?}");
        assert_eq!(mode(path), 0o600, "{path:?}");
        let was_new = old[path][0] == 2;
        assert_eq!(*content == old[path], was_new, "{path:?}");
    }
    restart(&setup, Some(&key), Some(grants)).await;
    assert_eq!(sealed_files(), upgraded);

    // A file the key does not open refuses to start, even one whose grant
    // needs a new sign-in anyway.
    let idle_file = &old_grants[1];
    let mut damaged = upgraded[idle_file].clone();
    *damaged.last_mut().expect("sealed bytes") ^= 1;
    fs::write(idle_file, &damaged).expect("damage the grant");
    restart(&setup, Some(&key), None).await;
    assert_eq!(fs::read(idle_file).expect("grant file"), damaged);
    fs::write(idle_file, &upgraded[idle_file]).expect("restore the grant");

    // The grant no bot could use was upgraded too, and a missing file only
    // costs its own server the sign-in.
    idle_status("connected").await;
    changed(&setup.harness, device, &assign(&idle, Value::Null)).await;
    fs::remove_file(&old_grants[0]).expect("lose a grant file");
    let rest: &[(&str, &str)] = &[(&alt, "access-2"), (&idle, "access-3")];
    restart(&setup, Some(&key), Some(rest)).await;

    // An integration profile alone, or a channel alone, also keeps a lost
    // key from being replaced.
    let forget = async |table: &str| {
        sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM croffle.{table}")))
            .execute(setup.pool())
            .await
            .expect("forget what was sealed");
    };
    forget("mcp_oauth_grants").await;
    forget("channel_connections").await;
    restart(&setup, None, None).await;
    assert!(!key_path.exists(), "no new key");
    forget("integration_profiles").await;
    add_channel().await;
    restart(&setup, None, None).await;
    assert!(!key_path.exists(), "no new key");

    assert!(
        !database_text(setup.pool()).await.contains(&key),
        "key in the database"
    );
    finish_clean(setup, &api, &secrets).await;
}

#[tokio::test]
async fn one_key_outlives_restarts_and_upgrades_and_is_never_replaced() {
    if let Ok(order) = std::env::var(CHILD_RESTART) {
        return restarted(&order).await;
    }
    if let Ok(base) = std::env::var(CHILD_BASE) {
        return key_life(&base).await;
    }
    let (mock, server, base) = mocks().await;
    let output = in_child(
        "one_key_outlives_restarts_and_upgrades_and_is_never_replaced",
        &[
            (ENDPOINTS, Some(&listed(&base))),
            (KEY, Some("")),
            (CHILD_BASE, Some(&base)),
        ],
    )
    .await;
    assert_secret_free("the engine's output", &output, &secret_map(&mock));
    server.stop().await;
}

/// Only active devices see the OAuth status and start, cancel, or
/// disconnect flows; nodes never do, and a server that a node calls never
/// signs in, whatever its URL. Bad requests change nothing.
async fn only_devices_and_strict_requests(base: &str) {
    let setup = start().await;
    let api = Api::new(setup.harness.addr(), base);
    let url = format!("{base}/mcp");
    let id = register(&setup, "Locked", &url, Value::Null).await;
    let key = &setup.device.key;
    nodes::grant(setup.pool(), setup.node.id, MCP | SHELL)
        .await
        .expect("grant mcp and shell");
    let on_node = add_on(setup.node.id, "On a node", &url, Value::Null);
    let on_node = id_of(&changed(&setup.harness, key, &on_node).await, "On a node");
    let program = json!({ "command": "npx" });
    let program = add_stdio(setup.node.id, "Program", program, Value::Null);
    let program = id_of(&changed(&setup.harness, key, &program).await, "Program");
    let unauthorized = r#"{"error":"unauthorized"}"#;
    let forbidden = r#"{"error":"forbidden"}"#;
    let invalid = r#"{"error":"invalid"}"#;

    // The old paired routes are genuinely absent, and the remaining
    // external callback has no native HTTP completion or HEAD side effect.
    for (method, path, status) in [
        ("GET", OAUTH, 404),
        ("POST", OAUTH, 404),
        ("POST", MANAGE, 404),
        ("POST", CALLBACK, 405),
        ("HEAD", CALLBACK, 405),
    ] {
        let raw = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
            api.addr
        );
        let response = send_raw(api.addr, raw.as_bytes()).await;
        assert_eq!(response.status, status, "{response:?}");
        response.assert_security_headers();
    }

    api.send("GET", OAUTH, &[], "")
        .await
        .assert_json(401, unauthorized);
    api.get_raw(&setup.node.key)
        .await
        .assert_json(403, forbidden);
    api.post(&setup.node.key, &json!({ "op": "start", "id": id }))
        .await
        .assert_json(403, forbidden);

    let hits = api.hits().await;
    let before = mcp_announcements(setup.pool()).await;
    for body in [
        json!({ "op": "start" }),
        json!({ "op": "start", "id": "0".repeat(32) }),
        json!({ "op": "start", "id": id, "extra": 1 }),
        json!({ "op": "start", "id": id, "client_secret": "x" }),
        json!({ "op": "start", "id": id, "client_id": "public client" }),
        json!({ "op": "start", "id": id, "scope": "a\"b" }),
        json!({ "op": "start", "id": id, "client_id": fake_credential() }),
        json!({ "op": "start", "id": id, "scope": fake_credential() }),
        json!({ "op": "connect", "id": id }),
        json!({ "op": "disconnect", "id": "0".repeat(32) }),
        json!({ "op": "cancel", "id": "0".repeat(32) }),
        json!({ "op": "start", "id": on_node }),
        json!({ "op": "start", "id": on_node, "client_id": PUBLIC_CLIENT }),
        json!({ "op": "cancel", "id": on_node }),
        json!({ "op": "disconnect", "id": on_node }),
        json!({ "op": "start", "id": program }),
        json!({ "op": "cancel", "id": program }),
        json!({ "op": "disconnect", "id": program }),
    ] {
        let response = api.post(key, &body).await;
        assert_eq!(response.status, 400, "{body}: {response:?}");
        response.assert_json(400, invalid);
    }
    // A cross-site request is refused before anything happens.
    api.send(
        "POST",
        OAUTH,
        &[
            "Content-Type: application/json".to_owned(),
            format!("Authorization: Bearer {key}"),
            "Origin: https://evil.example".to_owned(),
        ],
        &json!({ "op": "start", "id": id }).to_string(),
    )
    .await
    .assert_json(403, forbidden);
    // An engine reached over plain HTTP on a host that is not loopback has
    // no usable callback.
    let response = api
        .send_as(
            LAN,
            "GET",
            OAUTH,
            &[format!("Authorization: Bearer {key}")],
            "",
        )
        .await;
    assert_eq!(response.status, 200, "{response:?}");
    let status: Value = serde_json::from_str(&response.body).expect("JSON status");
    assert_eq!(status["enabled"], true);
    assert_eq!(status["redirect_uri"], Value::Null);
    api.send_as(
        LAN,
        "POST",
        OAUTH,
        &[
            "Content-Type: application/json".to_owned(),
            format!("Authorization: Bearer {key}"),
        ],
        &json!({ "op": "start", "id": id }).to_string(),
    )
    .await
    .assert_json(403, forbidden);
    // A caller cannot manufacture the trusted upgrade binding, even with
    // a syntactically valid cookie. Only a browser-marked upgrade sets it.
    let forged_name = format!("croffle_rpc_oauth_{}", "A".repeat(43));
    api.send(
        "POST",
        OAUTH,
        &[
            format!("Authorization: Bearer {key}"),
            format!("x-croffle-rpc-oauth-binding: {forged_name}"),
            format!("Cookie: {forged_name}={}", "B".repeat(43)),
        ],
        &json!({ "op": "start", "id": id }).to_string(),
    )
    .await
    .assert_json(403, forbidden);
    assert_eq!(api.hits().await, hits, "refusals contact nothing");
    assert_eq!(mcp_announcements(setup.pool()).await, before);
    assert_eq!(
        api.server(key, &id).await,
        json!({ "id": id, "status": "none", "pending": false })
    );
    assert_eq!(api.outcome(key, &id).await, Value::Null);
    assert_eq!(
        api.server(key, &on_node).await,
        json!({ "id": on_node, "status": "none", "pending": false })
    );
    assert_eq!(
        api.server(key, &program).await,
        json!({ "id": program, "status": "none", "pending": false })
    );
    // Cancel and disconnect without a flow or grant change nothing.
    api.op(key, "cancel", &id).await;
    api.op(key, "disconnect", &id).await;
    assert_eq!(mcp_announcements(setup.pool()).await, before);

    // A revoked device can no longer read or start.
    Auth::new(setup.pool().clone())
        .revoke(setup.other.id)
        .await
        .expect("revoke");
    api.get_raw(&setup.other.key)
        .await
        .assert_json(401, unauthorized);
    api.post(&setup.other.key, &json!({ "op": "start", "id": id }))
        .await
        .assert_json(401, unauthorized);
    setup.harness.finish().await;
}

#[tokio::test]
async fn only_active_devices_and_strict_requests_reach_oauth() {
    if let Ok(base) = std::env::var(CHILD_BASE) {
        return only_devices_and_strict_requests(&base).await;
    }
    let (_mock, server, base) = mocks().await;
    in_child(
        "only_active_devices_and_strict_requests_reach_oauth",
        &[
            (ENDPOINTS, Some(&listed(&base))),
            (KEY, Some(&fresh_key())),
            (CHILD_BASE, Some(&base)),
        ],
    )
    .await;
    server.stop().await;
}

/// The callback completes only the current flow of the device that started
/// it, once, with its cookie and state, while that device is active and
/// the server still registered.
async fn callback_rules(base: &str) {
    let setup = start().await;
    let api = Api::new(setup.harness.addr(), base);
    let key = &setup.device.key;
    let locked = register(&setup, "Locked", &format!("{base}/mcp"), Value::Null).await;
    let (failed, connected) = (FAILED.to_owned(), CONNECTED.to_owned());
    let none = json!({ "id": locked, "status": "none", "pending": false });
    let mut flow = api.start(key, &locked, None, None).await;
    let pending = json!({ "id": locked, "status": "none", "pending": true });
    assert_eq!(api.server(key, &locked).await, pending);
    assert_eq!(
        api.server(&setup.other.key, &locked).await,
        none,
        "only the initiating device"
    );

    // Without the cookie, with a wrong cookie or state, or at another
    // engine origin nothing is exchanged, and the flow keeps waiting.
    let query = api.approve(&flow).await;
    let tokens = |hits: &[Value]| token_requests(hits).len();
    let start = api.hits().await;
    assert_eq!(api.callback(&query, None).await, failed);
    let wrong_cookie = format!("{COOKIE}{locked}={}", "A".repeat(43));
    assert_eq!(api.callback(&query, Some(&wrong_cookie)).await, failed);
    let wrong_state = query.replace(&flow.state(), &"A".repeat(flow.state().len()));
    assert_eq!(api.callback(&wrong_state, Some(&flow.cookie)).await, failed);
    assert_eq!(api.server(key, &locked).await, pending);
    let elsewhere = api
        .callback_with("localhost", &query, Some(&flow.cookie), &[])
        .await;
    assert_eq!(elsewhere, failed);
    assert_eq!(tokens(&api.since(start).await), 0);

    // A denial ends the flow without a token request; the code that comes
    // after it is refused.
    let denied = format!("error=access_denied&state={}", flow.state());
    assert_eq!(api.callback(&denied, Some(&flow.cookie)).await, failed);
    assert_eq!(api.server(key, &locked).await, none);
    assert_eq!(api.outcome(key, &locked).await, "failed");
    assert_eq!(api.callback(&query, Some(&flow.cookie)).await, failed);
    assert_eq!(tokens(&api.since(start).await), 0);

    // A cross-site callback fails.
    flow = api.start(key, &locked, None, None).await;
    assert_eq!(api.outcome(key, &locked).await, Value::Null);
    let query = api.approve(&flow).await;
    let cross = ["Origin: https://evil.example".to_owned()];
    let host = setup.harness.addr().to_string();
    assert_eq!(
        api.callback_with(&host, &query, Some(&flow.cookie), &cross)
            .await,
        failed
    );
    assert_eq!(tokens(&api.since(start).await), 0);

    // A cancelled or replaced flow is stale.
    flow = api.start(key, &locked, None, None).await;
    api.op(key, "cancel", &locked).await;
    assert_eq!(api.server(key, &locked).await, none);
    assert_eq!(api.connect(&flow).await, failed);
    let first = api.start(key, &locked, None, None).await;
    let other_browser = Api::new(api.addr, base);
    let second = other_browser
        .start(&setup.other.key, &locked, None, None)
        .await;
    assert_eq!(
        api.server(key, &locked).await,
        none,
        "replaced by the other device"
    );
    let start = api.hits().await;
    assert_eq!(api.connect(&first).await, failed);
    assert_eq!(tokens(&api.since(start).await), 0);
    // The other device's flow cannot be completed with this one's cookie.
    let query = api.approve(&second).await;
    assert_eq!(api.callback(&query, Some(&first.cookie)).await, failed);

    // A revoked device's flow fails.
    let (third_id, third) = crate::support::mcp::pair(&setup.harness, Kind::Device).await;
    flow = api.start(&third, &locked, None, None).await;
    let query = api.approve(&flow).await;
    Auth::new(setup.pool().clone())
        .revoke(third_id)
        .await
        .expect("revoke");
    assert_eq!(api.callback(&query, Some(&flow.cookie)).await, failed);

    // A removed server's flow fails and leaves nothing.
    let gone = register(&setup, "Gone", &format!("{base}/alt"), Value::Null).await;
    flow = api.start(key, &gone, Some(PUBLIC_CLIENT), None).await;
    let query = api.approve(&flow).await;
    changed(&setup.harness, key, &remove(&gone)).await;
    assert_eq!(api.callback(&query, Some(&flow.cookie)).await, failed);
    assert!(api.server(key, &gone).await.is_null());

    // A disconnect ends a pending flow too.
    flow = api.start(key, &locked, None, None).await;
    let query = api.approve(&flow).await;
    api.op(key, "disconnect", &locked).await;
    assert_eq!(api.callback(&query, Some(&flow.cookie)).await, failed);

    // The current flow succeeds once; its replay fails.
    let before = mcp_announcements(setup.pool()).await;
    flow = api.start(key, &locked, None, None).await;
    let query = api.approve(&flow).await;
    assert_eq!(api.callback(&query, Some(&flow.cookie)).await, connected);
    assert_eq!(mcp_announcements(setup.pool()).await, before + 1);
    assert_eq!(api.outcome(key, &locked).await, "connected");
    assert_eq!(api.outcome(&setup.other.key, &locked).await, Value::Null);
    // The outcome pages are fixed pages.
    for page in [CONNECTED, FAILED] {
        let response = api.send("GET", page, &[], "").await;
        assert_eq!(response.status, 200, "{response:?}");
        assert!(
            response
                .header("content-type")
                .is_some_and(|kind| kind.starts_with("text/html")),
            "{response:?}"
        );
    }
    let start = api.hits().await;
    assert_eq!(api.callback(&query, Some(&flow.cookie)).await, failed);
    assert_eq!(tokens(&api.since(start).await), 0, "a replay sends no code");
    assert_eq!(
        api.server(key, &locked).await,
        json!({ "id": locked, "status": "connected", "pending": false })
    );
    assert_eq!(mcp_announcements(setup.pool()).await, before + 1);

    let (hits, _) = api.seen().await;
    // Every code went to the token endpoint at most once.
    let codes: Vec<String> = token_requests(&hits)
        .into_iter()
        .filter(|(grant, _)| grant == "authorization_code")
        .map(|(_, code)| code)
        .collect();
    assert_eq!(codes.len(), 1, "{hits:?}");

    // Two first upgrades may race before either browser has a cookie.
    // Their independent Set-Cookie names must coexist, and completing one
    // flow must not clear the proof needed by the other.
    let alt = register(&setup, "Concurrent", &format!("{base}/alt"), Value::Null).await;
    let left = Api::new(api.addr, base);
    let right = Api::new(api.addr, base);
    let (left_flow, right_flow) = tokio::join!(
        left.start(key, &locked, None, None),
        right.start(key, &alt, None, None),
    );
    let left_name = left_flow.cookie.split_once('=').expect("left cookie").0;
    let right_name = right_flow.cookie.split_once('=').expect("right cookie").0;
    assert_ne!(left_name, right_name);
    let (left_query, right_query) =
        tokio::join!(left.approve(&left_flow), right.approve(&right_flow),);
    assert_eq!(
        api.callback(&left_query, Some(&right_flow.cookie)).await,
        failed
    );
    let jar = format!("{}; {}", left_flow.cookie, right_flow.cookie);
    let duplicate = format!("{jar}; {}", left_flow.cookie);
    assert_eq!(api.callback(&left_query, Some(&duplicate)).await, failed);
    assert_eq!(api.callback(&left_query, Some(&jar)).await, connected);
    assert_eq!(api.callback(&right_query, Some(&jar)).await, connected);
    for browser in [&left, &right, &other_browser] {
        api.answers.lock().expect("answers").extend(
            browser
                .answers
                .lock()
                .expect("browser answers")
                .iter()
                .cloned(),
        );
    }
    let (_, secrets) = api.seen().await;
    finish_clean(setup, &api, &secrets).await;
}

#[tokio::test]
async fn callbacks_complete_only_the_current_flow_once() {
    if let Ok(base) = std::env::var(CHILD_BASE) {
        return callback_rules(&base).await;
    }
    let (mock, server, base) = mocks().await;
    let output = in_child(
        "callbacks_complete_only_the_current_flow_once",
        &[
            (ENDPOINTS, Some(&listed(&base))),
            (KEY, Some(&fresh_key())),
            (CHILD_BASE, Some(&base)),
        ],
    )
    .await;
    assert_secret_free("the engine's output", &output, &secret_map(&mock));
    server.stop().await;
}

/// The native app starts a flow whose callback it serves on its own
/// loopback port, also when the engine's address has no usable callback,
/// and relays that callback as its device. Only that device with the flow's
/// port, cookie, and state completes it, once; a browser neither starts nor
/// completes such a flow, nor the app a browser's.
async fn app_rules(base: &str) {
    let setup = start().await;
    let api = Api::new(setup.harness.addr(), base);
    let key = setup.device.key.as_str();
    let id = register(&setup, "Locked", &format!("{base}/mcp"), Value::Null).await;
    let state =
        |status: &str, pending: bool| json!({ "id": id, "status": status, "pending": pending });
    let tokens = async |from: usize| token_requests(&api.since(from).await).len();
    let port = |value: &str| format!("{PORT_HEADER}: {value}");
    let app_port = APP_PORT.to_string();

    // Typed ports outside the unprivileged u16 range, or a native start
    // from a browser, start nothing; the body names no callback.
    let hits = api.hits().await;
    let body = json!({ "op": "start", "id": id });
    let device = |extra: &[String]| {
        let mut headers = vec![
            "Content-Type: application/json".to_owned(),
            format!("Authorization: Bearer {key}"),
        ];
        headers.extend_from_slice(extra);
        headers
    };
    for value in ["80", "1023", "65536", "4294967295"] {
        // Nor does it fall back to a browser's flow where one could start.
        for host in [LAN, &api.addr.to_string()] {
            let headers = device(&[port(value)]);
            let response = api
                .send_as(host, "POST", OAUTH, &headers, &body.to_string())
                .await;
            assert_refused(value, &response, INVALID);
        }
    }
    let from_page = [
        format!("Origin: http://{LAN}"),
        "Origin: null".to_owned(),
        "Origin: https://evil.example".to_owned(),
        "Sec-Fetch-Site: same-origin".to_owned(),
        "Sec-Fetch-Site: cross-site".to_owned(),
        "Sec-Fetch-Site: none".to_owned(),
    ];
    let strange: Vec<_> = from_page
        .into_iter()
        .map(|header| (vec![port(&app_port), header], FORBIDDEN))
        .collect();
    for (extra, refusal) in &strange {
        let response = api
            .send_as(LAN, "POST", OAUTH, &device(extra), &body.to_string())
            .await;
        assert_refused(&format!("{extra:?}"), &response, *refusal);
    }
    for (field, value) in [
        ("port", json!(APP_PORT)),
        ("redirect_uri", json!(loopback(APP_PORT))),
    ] {
        let mut body = body.clone();
        body[field] = value;
        let headers = app_headers(key, &app_port);
        let response = api
            .send_as(LAN, "POST", OAUTH, &headers, &body.to_string())
            .await;
        assert_refused(field, &response, INVALID);
    }
    for (wrong, status) in [(setup.node.key.as_str(), 403), ("unknown", 401)] {
        let headers = app_headers(wrong, &app_port);
        let response = api
            .send_as(LAN, "POST", OAUTH, &headers, &body.to_string())
            .await;
        assert_eq!(response.status, status, "{response:?}");
    }
    assert_eq!(api.hits().await, hits, "refusals contact nothing");
    assert_eq!(api.server(key, &id).await, state("none", false));
    assert_eq!(api.outcome(key, &id).await, Value::Null);

    // The callback is exactly the port's, at registration and in the
    // authorization URL.
    for port in [1024, 65_535] {
        let start = api.hits().await;
        let flow = api.start_in_app(key, &id, port).await;
        assert_eq!(flow.param("redirect_uri"), Some(loopback(port)));
        let hits = api.since(start).await;
        let registration = hits.iter().find(|hit| hit["path"] == "/register");
        assert_eq!(
            registration.expect("registration")["detail"]["redirect_uris"],
            json!([loopback(port)])
        );
    }

    // Whatever is not the app's own relay of this flow exchanges nothing
    // and leaves it waiting.
    let flow = api.start_in_app(key, &id, APP_PORT).await;
    let cookie = Some(flow.cookie.as_str());
    let query = api.approve_at(&flow, &loopback(APP_PORT)).await;
    let start = api.hits().await;
    let other = setup.other.key.as_str();
    let wrong_cookie = format!("{COOKIE}{id}={}", "A".repeat(43));
    let wrong_state = query.replace(&flow.state(), &"A".repeat(flow.state().len()));
    let twice = format!("{query}&state={}", flow.state());
    for (what, key, port, query, cookie) in [
        ("another device", other, APP_PORT, &query, cookie),
        ("another port", key, APP_PORT + 1, &query, cookie),
        ("no cookie", key, APP_PORT, &query, None),
        (
            "a wrong cookie",
            key,
            APP_PORT,
            &query,
            Some(wrong_cookie.as_str()),
        ),
        ("a wrong state", key, APP_PORT, &wrong_state, cookie),
        ("two states", key, APP_PORT, &twice, cookie),
        ("no query", key, APP_PORT, &String::new(), cookie),
    ] {
        let response = api.relay(key, port, query, cookie).await;
        assert_refused(what, &response, FORBIDDEN);
        assert_eq!(
            api.server(&setup.device.key, &id).await,
            state("none", true)
        );
    }
    for (wrong, status) in [(setup.node.key.as_str(), 403), ("unknown", 401)] {
        let response = api.relay(wrong, APP_PORT, &query, cookie).await;
        assert_eq!(response.status, status, "{response:?}");
    }
    let sent = json!({ "query": query });
    let cookie_header = format!("Cookie: {}", flow.cookie);
    for (extra, refusal) in &strange {
        let mut headers = device(extra);
        headers.push(cookie_header.clone());
        let response = api
            .send_as(LAN, "POST", CALLBACK, &headers, &sent.to_string())
            .await;
        assert_refused(&format!("{extra:?}"), &response, *refusal);
    }
    let mut headers = device(std::slice::from_ref(&cookie_header));
    let response = api
        .send_as(LAN, "POST", CALLBACK, &headers, &sent.to_string())
        .await;
    assert_refused("no port", &response, INVALID);
    headers.push(port(&app_port));
    for body in [
        json!({ "query": query, "port": APP_PORT }),
        json!({ "query": [query] }),
        json!([query]),
    ] {
        let response = api
            .send_as(LAN, "POST", CALLBACK, &headers, &body.to_string())
            .await;
        assert_refused("a strange body", &response, INVALID);
    }
    // The domain bound still applies after a credited RPC upload.
    let long = json!({ "query": "a".repeat(1_048_576) });
    let response = api
        .send_as(LAN, "POST", CALLBACK, &headers, &long.to_string())
        .await;
    assert_eq!(response.status, 413, "{response:?}");
    for host in [LAN, &format!("127.0.0.1:{APP_PORT}")] {
        for extra in [
            Vec::new(),
            vec![format!("Authorization: Bearer {key}"), port(&app_port)],
        ] {
            let page = api.callback_with(host, &query, cookie, &extra).await;
            assert_eq!(page, FAILED, "a browser's callback");
        }
    }
    assert_eq!(api.server(key, &id).await, state("none", true));
    assert_eq!(tokens(start).await, 0);

    // The app's relay connects, once.
    let before = mcp_announcements(setup.pool()).await;
    let ok = r#"{"ok":true}"#;
    api.relay(key, APP_PORT, &query, cookie)
        .await
        .assert_json(200, ok);
    assert_eq!(api.server(key, &id).await, state("connected", false));
    assert_eq!(api.outcome(key, &id).await, "connected");
    assert_eq!(api.outcome(other, &id).await, Value::Null);
    let hits = api.since(start).await;
    let exchange = hits.last().expect("token request");
    assert_eq!(exchange["path"], "/token");
    assert_eq!(exchange["detail"]["redirect_uri"], loopback(APP_PORT));
    assert_eq!(exchange["detail"]["code_verifier"], "verifier");
    let replay = api.relay(key, APP_PORT, &query, cookie).await;
    assert_refused("a replay", &replay, FORBIDDEN);
    assert_eq!(api.callback(&query, cookie).await, FAILED);
    assert_eq!(tokens(start).await, 1, "a replay sends no code");
    assert_eq!(mcp_announcements(setup.pool()).await, before + 1);

    // Even where both have the same callback URL, a browser's flow ends
    // only at the browser's callback, and the app's only through its relay.
    let own = api.addr.port();
    assert_eq!(loopback(own), api.redirect_uri());
    // The name of a browser's proof is random base64url, while the app's
    // cookie is named after the server's hex ID. So a proof with a `-` in
    // its name is already malformed as the app's cookie, and any other one
    // belongs to no flow of the app. The upgrade reuses these fixed proofs.
    for (first, refusal) in [("A", FORBIDDEN), ("-", INVALID)] {
        let rest = "A".repeat(42);
        let proof = format!("croffle_rpc_oauth_{first}{rest}={}", "B".repeat(42) + "A");
        *api.proof.lock().expect("browser proof") = Some(proof.clone());
        let start = api.hits().await;
        let flow = api.start(key, &id, None, None).await;
        assert_eq!(flow.cookie, proof, "the upgrade keeps the browser's proof");
        let query = api.approve(&flow).await;
        let relayed = api.relay(key, own, &query, Some(&flow.cookie)).await;
        assert_refused("a browser's flow", &relayed, refusal);
        assert_eq!(api.server(key, &id).await, state("connected", true));
        assert_eq!(tokens(start).await, 0);
        assert_eq!(api.callback(&query, Some(&flow.cookie)).await, CONNECTED);
    }
    let start = api.hits().await;
    let flow = api.start_in_app(key, &id, own).await;
    let query = api.approve(&flow).await;
    assert_eq!(api.callback(&query, Some(&flow.cookie)).await, FAILED);
    assert_eq!(api.server(key, &id).await, state("connected", true));
    assert_eq!(tokens(start).await, 0);
    api.relay(key, own, &query, Some(&flow.cookie))
        .await
        .assert_json(200, ok);
    assert_eq!(tokens(start).await, 1);

    // A denial, or an answer of another issuer, ends the flow as failed
    // without a token request and keeps the grant.
    let start = api.hits().await;
    for denied in [true, false] {
        let flow = api.start_in_app(key, &id, APP_PORT).await;
        let query = if denied {
            format!("error=access_denied&state={}", flow.state())
        } else {
            let query = api.approve_at(&flow, &loopback(APP_PORT)).await;
            query.replace("iss=", "iss=x")
        };
        let response = api.relay(key, APP_PORT, &query, Some(&flow.cookie)).await;
        assert_refused("a refusal", &response, ENDED);
        assert_eq!(api.server(key, &id).await, state("connected", false));
        assert_eq!(api.outcome(key, &id).await, "failed");
    }

    // The starting device's cancel, a newer start, and its revocation end
    // the app's flow; another device's cancel does not.
    let flow = api.start_in_app(key, &id, APP_PORT).await;
    let query = api.approve_at(&flow, &loopback(APP_PORT)).await;
    api.op(other, "cancel", &id).await;
    assert_eq!(api.server(key, &id).await, state("connected", true));
    api.op(key, "cancel", &id).await;
    assert_eq!(api.server(key, &id).await, state("connected", false));
    let late = api.relay(key, APP_PORT, &query, Some(&flow.cookie)).await;
    assert_refused("a cancelled flow", &late, FORBIDDEN);
    let flow = api.start_in_app(key, &id, APP_PORT).await;
    let query = api.approve_at(&flow, &loopback(APP_PORT)).await;
    api.start(key, &id, None, None).await;
    let late = api.relay(key, APP_PORT, &query, Some(&flow.cookie)).await;
    assert_refused("a replaced flow", &late, FORBIDDEN);
    assert_eq!(api.server(key, &id).await, state("connected", true));
    let (third_id, third) = crate::support::mcp::pair(&setup.harness, Kind::Device).await;
    let flow = api.start_in_app(&third, &id, APP_PORT).await;
    let query = api.approve_at(&flow, &loopback(APP_PORT)).await;
    Auth::new(setup.pool().clone())
        .revoke(third_id)
        .await
        .expect("revoke");
    let late = api
        .relay(&third, APP_PORT, &query, Some(&flow.cookie))
        .await;
    assert_eq!(late.status, 401, "{late:?}");
    assert_eq!(tokens(start).await, 0);

    let (_, secrets) = api.seen().await;
    finish_clean(setup, &api, &secrets).await;
}

#[tokio::test]
async fn the_native_app_relays_only_its_own_loopback_flow() {
    if let Ok(base) = std::env::var(CHILD_BASE) {
        return app_rules(&base).await;
    }
    let (mock, server, base) = mocks().await;
    let output = in_child(
        "the_native_app_relays_only_its_own_loopback_flow",
        &[
            (ENDPOINTS, Some(&listed(&base))),
            (KEY, Some(&fresh_key())),
            (CHILD_BASE, Some(&base)),
        ],
    )
    .await;
    assert_secret_free("the engine's output", &output, &secret_map(&mock));
    server.stop().await;
}

/// A sign-in that the agent asked for with `/manage` and the setup's other
/// device approved, which started it.
struct Managed<'a> {
    setup: &'a Setup,
    api: &'a Api,
    /// The tool call that waits for the end of the flow.
    call: JoinHandle<Result<String, Fault>>,
    approval: i64,
    flow: Flow,
    /// Where the native app serves the callback; `None` for a browser.
    port: Option<u16>,
}

impl<'a> Managed<'a> {
    /// Asks for the sign-in to server `id` in the setup's turn and approves
    /// it in the app on `port` or in a browser.
    async fn start(setup: &'a Setup, api: &'a Api, id: &str, port: Option<u16>) -> Self {
        let body = json!({ "op": "start", "id": id });
        let request = json!({ "op": "change_mcp_oauth", "body": body });
        let asked = Asked::new(setup, &request).await;
        Self::approve(setup, api, id, asked, port).await
    }

    /// Approves `asked`, the sign-in to server `id`. The device gets the
    /// link and the cookie at once, and the call goes on waiting.
    async fn approve(
        setup: &'a Setup,
        api: &'a Api,
        id: &str,
        asked: Asked,
        port: Option<u16>,
    ) -> Self {
        let Asked { call, approval } = asked;
        let key = &setup.other.key;
        let body = json!({ "approval_id": approval, "action": "approve", "values": {} });
        let body = body.to_string();
        let response = if let Some(port) = port {
            let headers = app_headers(key, &port.to_string());
            api.send_as(LAN, "POST", MANAGE, &headers, &body).await
        } else {
            let headers = [
                "Content-Type: application/json".to_owned(),
                format!("Authorization: Bearer {key}"),
                format!("Origin: {}", api.origin()),
            ];
            api.send("POST", MANAGE, &headers, &body).await
        };
        assert_eq!(response.status, 200, "{response:?}");
        let answer: Value = serde_json::from_str(&response.body).expect("JSON answer");
        let url = &answer["private"]["url"];
        assert_eq!(answer, json!({ "ok": true, "private": { "url": url } }));
        let flow = api.started(id, &response, url, port.is_some());
        let managed = Self {
            setup,
            api,
            call,
            approval,
            flow,
            port,
        };
        let redirect = managed.flow.param("redirect_uri");
        assert_eq!(redirect, Some(managed.redirect_uri()));
        managed.waits("only approved").await;
        managed
    }

    fn redirect_uri(&self) -> String {
        self.port.map_or_else(|| self.api.redirect_uri(), loopback)
    }

    /// The user agrees at the provider; answers the redirect's query.
    async fn agree(&self) -> String {
        self.api.approve_at(&self.flow, &self.redirect_uri()).await
    }

    /// The query of a redirect after the user refused at the provider.
    fn refusal(&self) -> String {
        format!("error=access_denied&state={}", self.flow.state())
    }

    /// The redirect arrives with `query` where the flow was started, with its
    /// cookie; whether that connected the server.
    async fn redirect(&self, query: &str) -> bool {
        let cookie = Some(self.flow.cookie.as_str());
        match self.port {
            Some(port) => {
                let key = &self.setup.other.key;
                self.api.relay(key, port, query, cookie).await.status == 200
            }
            None => self.api.callback(query, cookie).await == CONNECTED,
        }
    }

    /// The outcomes logged for the approval: kind and text.
    async fn outcomes(&self) -> Vec<(String, String)> {
        let log = self.setup.log().await;
        log.into_iter()
            .filter(|(kind, approval, ..)| {
                *approval == self.approval && matches!(kind.as_str(), "result" | "error")
            })
            .map(|(kind, .., text)| (kind, text))
            .collect()
    }

    /// Asserts that the call still waits after `what`.
    async fn waits(&self, what: &str) {
        assert!(self.outcomes().await.is_empty(), "{what}");
        assert!(!self.call.is_finished(), "{what}");
    }

    /// What the call ends with.
    async fn answer(&mut self) -> Result<String, Fault> {
        tokio::time::timeout(WAIT, &mut self.call)
            .await
            .expect("the sign-in's call ends in time")
            .expect("the sign-in's call")
    }

    /// Asserts that the call ends with `expected` and is logged so, once.
    async fn ends(&mut self, what: &str, expected: Result<&str, Fault>) {
        assert_eq!(self.answer().await, expected.map(str::to_owned), "{what}");
        self.stays(what, expected).await;
    }

    /// Asserts that `expected` is still the call's only logged outcome.
    async fn stays(&self, what: &str, expected: Result<&str, Fault>) {
        let (kind, text) = match expected {
            Ok(_) => ("result", "ok"),
            Err(fault) => ("error", fault.code()),
        };
        let logged = [(kind.to_owned(), text.to_owned())];
        assert_eq!(self.outcomes().await, logged, "{what}");
    }
}

/// The messages and turns of the setup's chat so far.
async fn turns(setup: &Setup) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM croffle.events \
         WHERE session_id = $1 AND kind IN ('user', 'ai_started')",
    )
    .bind(setup.session)
    .fetch_one(setup.pool())
    .await
    .expect("count turns")
}

/// A sign-in the agent asks for with `/manage` starts for the device that
/// approves it: at the native app's port when the app names it with the
/// approval, never at one the agent names. The model learns no URL, only
/// that the sign-in connected, once that device handed in its redirect.
async fn managed_rules(base: &str) {
    let mut setup = start().await;
    permit(&setup, setup.bot, true).await;
    setup.turn = caused(&setup, setup.session, &[setup.bot], "user").await[0];
    let api = Api::new(setup.harness.addr(), base);
    let id = register(&setup, "Locked", &format!("{base}/mcp"), Value::Null).await;
    let key = setup.other.key.as_str();
    let request = |extra: Value| {
        let mut body = json!({ "op": "start", "id": id });
        for (name, value) in extra.as_object().expect("fields") {
            body[name] = value.clone();
        }
        json!({ "op": "change_mcp_oauth", "body": body })
    };
    let approve = async |approval: i64, headers: &[String]| {
        let body = json!({ "approval_id": approval, "action": "approve", "values": {} });
        api.send_as(LAN, "POST", MANAGE, headers, &body.to_string())
            .await
    };
    let app = app_headers(key, &APP_PORT.to_string());
    // The same device in a browser, which names no port.
    let browser = &app[..2];

    let hits = api.hits().await;
    for (request, headers, status, fault) in [
        (request(json!({})), browser, 403, Fault::Forbidden),
        (
            request(json!({ "port": APP_PORT })),
            browser,
            400,
            Fault::Invalid,
        ),
        (
            request(json!({ "redirect_uri": loopback(APP_PORT + 1) })),
            &app[..],
            400,
            Fault::Invalid,
        ),
    ] {
        let asked = Asked::new(&setup, &request).await;
        let response = approve(asked.approval, headers).await;
        assert_eq!(response.status, status, "{request}: {response:?}");
        assert_eq!(finished(asked.call).await, Err(fault), "{request}");
    }

    // The port is for a sign-in alone and never comes from a page: neither
    // approval uses up the request.
    let create = json!({ "op": "create_bot", "body": { "name": "Port" } });
    let other = Asked::new(&setup, &create).await;
    let response = approve(other.approval, &app).await;
    assert_refused("another operation", &response, INVALID);
    assert_eq!(setup.approval(other.approval).await.0, "pending");
    assert_eq!(approve(other.approval, browser).await.status, 200);
    assert!(finished(other.call).await.is_ok());
    let asked = Asked::new(&setup, &request(json!({}))).await;
    for page in [
        format!("Origin: http://{LAN}"),
        "Sec-Fetch-Site: same-origin".to_owned(),
    ] {
        let headers = [&app[..], &[page]].concat();
        let response = approve(asked.approval, &headers).await;
        assert_refused("a page's approval", &response, FORBIDDEN);
        assert_eq!(setup.approval(asked.approval).await.0, "pending");
    }
    assert_eq!(api.hits().await, hits, "refusals contact nothing");

    // The flow is the approving device's, not that of the turn. What does
    // not complete it does not end the call either.
    let mut sign_in = Managed::approve(&setup, &api, &id, asked, Some(APP_PORT)).await;
    let query = sign_in.agree().await;
    let flow = &sign_in.flow;
    let cookie = Some(flow.cookie.as_str());
    let wrong_cookie = format!("{COOKIE}{id}={}", "A".repeat(43));
    let wrong_state = query.replace(&flow.state(), &"A".repeat(flow.state().len()));
    let turn = setup.device.key.as_str();
    for (what, key, port, query, cookie) in [
        ("the turn's device", turn, APP_PORT, &query, cookie),
        ("another port", key, APP_PORT + 1, &query, cookie),
        ("no cookie", key, APP_PORT, &query, None),
        (
            "a wrong cookie",
            key,
            APP_PORT,
            &query,
            Some(wrong_cookie.as_str()),
        ),
        ("a wrong state", key, APP_PORT, &wrong_state, cookie),
    ] {
        let response = api.relay(key, port, query, cookie).await;
        assert_refused(what, &response, FORBIDDEN);
        sign_in.waits(what).await;
    }
    assert_eq!(api.callback(&query, cookie).await, FAILED);
    sign_in.waits("a browser's callback").await;
    let (hits, _) = api.seen().await;
    assert!(token_requests(&hits).is_empty(), "{hits:?}");
    api.relay(key, APP_PORT, &query, cookie)
        .await
        .assert_json(200, r#"{"ok":true}"#);
    sign_in.ends("the app's redirect", Ok(SIGNED_IN)).await;
    assert_eq!(api.outcome(key, &id).await, "connected");
    assert_eq!(api.outcome(&setup.device.key, &id).await, Value::Null);

    let (hits, secrets) = api.seen().await;
    assert_eq!(token_requests(&hits).len(), 1, "{hits:?}");
    finish_clean(setup, &api, &secrets).await;
}

/// The call of a sign-in ends with exactly the flow its approval started, in
/// the app or in a browser, and the same turn then uses the server. A
/// refusal, a cancelled or replaced flow, and the end of the turn end it
/// without that, and nothing that arrives later changes its outcome.
async fn managed_ends(base: &str) {
    let mut setup = start().await;
    permit(&setup, setup.bot, true).await;
    setup.store_approvals(setup.bot, &["mcp_setup"]).await;
    setup.turn = caused(&setup, setup.session, &[setup.bot], "user").await[0];
    let api = Api::new(setup.harness.addr(), base);
    let key = setup.other.key.as_str();
    let id = register(&setup, "Locked", &format!("{base}/mcp"), Value::Null).await;
    let alt = register(&setup, "Alt", &format!("{base}/alt"), Value::Null).await;
    let main = Turn::main(&setup);
    let started = turns(&setup).await;
    let app = Some(APP_PORT);
    let hi = json!({ "text": "hi" });

    for (port, token) in [(app, "access-2"), (None, "access-4")] {
        let mut sign_in = Managed::start(&setup, &api, &id, port).await;
        // Another server, signed in to from Settings on the same device.
        let other = api.start(key, &alt, Some(PUBLIC_CLIENT), None).await;
        assert_eq!(api.connect(&other).await, CONNECTED);
        sign_in.waits("another server's sign-in").await;
        let query = sign_in.agree().await;
        let state = sign_in.flow.state();
        let wrong = query.replace(&state, &"A".repeat(state.len()));
        assert!(!sign_in.redirect(&wrong).await);
        sign_in.waits("a wrong state").await;
        assert!(sign_in.redirect(&query).await);
        sign_in.ends("connected", Ok(SIGNED_IN)).await;
        // The turn that waited goes on with the account.
        assert_eq!(
            ask(&setup, main, &call(&id, "echo", &hi)).await,
            Ok(echo(&hi, token))
        );

        // The same redirect again ends neither call.
        let mut next = Managed::start(&setup, &api, &id, port).await;
        assert!(!sign_in.redirect(&query).await);
        sign_in.stays("a replay", Ok(SIGNED_IN)).await;
        next.waits("the replay of an earlier redirect").await;

        // Refused by the user, by its issuer, or at the token endpoint.
        assert!(!next.redirect(&next.refusal()).await);
        next.ends("a denial", Err(Fault::Unavailable)).await;
        for (from, to) in [("iss=", "iss=x"), ("code=", "code=x")] {
            let mut refused = Managed::start(&setup, &api, &id, port).await;
            let query = refused.agree().await;
            assert!(!refused.redirect(&query.replace(from, to)).await);
            refused.ends(to, Err(Fault::Unavailable)).await;
            assert!(!refused.redirect(&query).await);
            refused.stays(to, Err(Fault::Unavailable)).await;
        }

        // Cancelled by its device alone, or with the server's grant.
        for op in ["cancel", "disconnect"] {
            let mut ended = Managed::start(&setup, &api, &id, port).await;
            let query = ended.agree().await;
            api.op(&setup.device.key, "cancel", &id).await;
            ended.waits("another device's cancel").await;
            api.op(key, op, &id).await;
            ended.ends(op, Err(Fault::Conflict)).await;
            assert!(!ended.redirect(&query).await);
            ended.stays(op, Err(Fault::Conflict)).await;
        }
    }

    // Replaced from Settings, whose own sign-in tells the turn nothing, and
    // by the turn's next request.
    let mut replaced = Managed::start(&setup, &api, &id, app).await;
    let query = replaced.agree().await;
    let settings = api.start(key, &id, None, None).await;
    replaced.ends("replaced", Err(Fault::Conflict)).await;
    assert!(!replaced.redirect(&query).await);
    assert_eq!(api.connect(&settings).await, CONNECTED);
    replaced.stays("replaced", Err(Fault::Conflict)).await;
    let mut first = Managed::start(&setup, &api, &id, app).await;
    let mut second = Managed::start(&setup, &api, &id, app).await;
    first.ends("asked again", Err(Fault::Conflict)).await;
    second.waits("the end of the flow it replaced").await;
    assert!(second.redirect(&second.agree().await).await);
    second.ends("the newer one", Ok(SIGNED_IN)).await;
    first.stays("asked again", Err(Fault::Conflict)).await;

    // The server is removed.
    let mut gone = Managed::start(&setup, &api, &alt, app).await;
    let query = gone.agree().await;
    changed(&setup.harness, key, &remove(&alt)).await;
    gone.ends("removed", Err(Fault::Conflict)).await;
    assert!(!gone.redirect(&query).await);

    // The turn is stopped or loses its lease. Its sign-in may still finish,
    // but the turn does not come back for it.
    for (what, stopped, lease) in [("stopped", true, HOUR), ("expired", false, -1.0)] {
        let mut late = Managed::start(&setup, &api, &id, app).await;
        let query = late.agree().await;
        setup.update(setup.turn, stopped, lease).await;
        setup.events.notify();
        late.ends(what, Err(Fault::Conflict)).await;
        late.redirect(&query).await;
        late.stays(what, Err(Fault::Conflict)).await;
        setup.update(setup.turn, false, HOUR).await;
    }
    let mut dropped = Managed::start(&setup, &api, &id, app).await;
    let query = dropped.agree().await;
    dropped.call.abort();
    assert!((&mut dropped.call).await.is_err(), "the call was dropped");
    dropped.redirect(&query).await;
    assert!(dropped.outcomes().await.is_empty(), "nobody waited");

    // The approving device is revoked.
    let mut revoked = Managed::start(&setup, &api, &id, app).await;
    let query = revoked.agree().await;
    Auth::new(setup.pool().clone())
        .revoke(setup.other.id)
        .await
        .expect("revoke");
    assert_eq!(revoked.answer().await, Err(Fault::Unauthorized));
    assert!(!revoked.redirect(&query).await);

    assert_eq!(turns(&setup).await, started, "no message and no new turn");
    let (_, secrets) = api.seen().await;
    finish_clean(setup, &api, &secrets).await;
}

#[tokio::test]
async fn an_approved_sign_in_ends_its_own_waiting_call_alone() {
    if let Ok(base) = std::env::var(CHILD_BASE) {
        return managed_ends(&base).await;
    }
    let (mock, server, base) = mocks().await;
    let output = in_child(
        "an_approved_sign_in_ends_its_own_waiting_call_alone",
        &[
            (ENDPOINTS, Some(&listed(&base))),
            (KEY, Some(&fresh_key())),
            (CHILD_BASE, Some(&base)),
        ],
    )
    .await;
    assert_secret_free("the engine's output", &output, &secret_map(&mock));
    server.stop().await;
}

#[tokio::test]
async fn an_approved_sign_in_uses_the_approving_apps_port_alone() {
    if let Ok(base) = std::env::var(CHILD_BASE) {
        return managed_rules(&base).await;
    }
    let (mock, server, base) = mocks().await;
    let output = in_child(
        "an_approved_sign_in_uses_the_approving_apps_port_alone",
        &[
            (ENDPOINTS, Some(&listed(&base))),
            (KEY, Some(&fresh_key())),
            (CHILD_BASE, Some(&base)),
        ],
    )
    .await;
    assert_secret_free("the engine's output", &output, &secret_map(&mock));
    server.stop().await;
}

fn secret_map(mock: &Mock) -> HashMap<String, String> {
    mock.lock().labels.clone()
}

/// Asserts that no secret is in the database, in an engine answer, or in
/// a plaintext file, then ends the test.
async fn finish_clean(setup: Setup, api: &Api, secrets: &HashMap<String, String>) {
    assert!(!secrets.is_empty());
    assert_secret_free("the database", &database_text(setup.pool()).await, secrets);
    let answers = api.answers.lock().expect("answers lock").join("\n");
    assert_secret_free("the engine's answers", &answers, secrets);
    for file in files(&ai_home()) {
        let bytes = fs::read(&file).expect("read file");
        let text = String::from_utf8_lossy(&bytes);
        assert_secret_free(&file.display().to_string(), &text, secrets);
    }
    setup.harness.finish().await;
}

/// A sign-in, saved or under way, belongs to the address and the caller it was
/// made for: a new name keeps it, anything else forgets it for good, whatever
/// is still on its way, and nothing a turn read at the old address is used for
/// the new one.
async fn edit_rules(base: &str) {
    let setup = start().await;
    let api = Api::new(setup.harness.addr(), base);
    let key = &setup.device.key;
    let main = Turn::main(&setup);
    setup.store_approvals(main.bot, &[]).await;
    let (mcp_url, alt_url) = (format!("{base}/mcp"), format!("{base}/alt"));
    let id = register(&setup, "Locked", &mcp_url, Value::Null).await;
    let state =
        |status: &str, pending: bool| json!({ "id": id, "status": status, "pending": pending });
    let edit = async |change: Value| {
        let before = mcp_announcements(setup.pool()).await;
        changed(&setup.harness, key, &change).await;
        assert_eq!(mcp_announcements(setup.pool()).await, before + 1);
    };
    let hi = json!({ "text": "hi" });
    let echo_call = call(&id, "echo", &hi);
    let search = json!({ "op": "tools", "id": id, "query": "echo" });

    // Signed in, with another sign-in under way: both outlive a new name.
    let flow = api.start(key, &id, None, None).await;
    assert_eq!(api.connect(&flow).await, CONNECTED);
    let flow = api.start(key, &id, None, None).await;
    let grants = grant_files();
    assert_eq!(grants.len(), 1);
    edit(update(&id, "Renamed", &mcp_url)).await;
    assert_eq!(api.server(key, &id).await, state("connected", true));
    assert_eq!(grant_files(), grants);
    assert_eq!(
        ask(&setup, main, &echo_call).await,
        Ok(echo(&hi, "access-1"))
    );
    assert_eq!(api.connect(&flow).await, CONNECTED);
    assert_eq!(
        ask(&setup, main, &echo_call).await,
        Ok(echo(&hi, "access-2"))
    );

    // Another address ends both. The turn reads the tools there anew, and
    // without the token.
    let from = api.hits().await;
    assert!(ask(&setup, main, &search).await.is_ok());
    assert!(ask(&setup, main, &search).await.is_ok());
    assert_eq!(
        mcp_calls(&api.since(from).await, "/mcp"),
        session("tools/list", "access-2"),
        "read once"
    );
    let flow = api.start(key, &id, None, None).await;
    let query = api.approve(&flow).await;
    edit(update(&id, "Renamed", &alt_url)).await;
    assert_eq!(api.server(key, &id).await, state("none", false));
    assert_eq!(api.outcome(key, &id).await, Value::Null);
    assert!(grant_files().is_empty(), "{:?}", grant_files());
    let rows: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM croffle.mcp_oauth_grants) \
         + (SELECT count(*) FROM croffle.mcp_oauth_pending)",
    )
    .fetch_one(setup.pool())
    .await
    .expect("count grants and flows");
    assert_eq!(rows, 0);
    let from = api.hits().await;
    assert_eq!(api.callback(&query, Some(&flow.cookie)).await, FAILED);
    assert_eq!(api.server(key, &id).await, state("none", false));
    assert!(ask(&setup, main, &search).await.is_ok());
    let hits = api.since(from).await;
    assert!(token_requests(&hits).is_empty());
    assert!(mcp_calls(&hits, "/mcp").is_empty());
    assert_eq!(mcp_calls(&hits, "/alt"), session("tools/list", "none"));

    // An answer that comes from the old address after the edit, refusing its
    // token, is not taken for one about the new sign-in.
    edit(update(&id, "Renamed", &mcp_url)).await;
    let flow = api.start(key, &id, None, None).await;
    assert_eq!(api.connect(&flow).await, CONNECTED);
    api.control(json!({ "reject_call": true, "hold_calls": true }))
        .await;
    let from = api.hits().await;
    let late = spawn(&setup, main, &echo_call);
    let sent = async {
        while !api
            .since(from)
            .await
            .iter()
            .any(|hit| hit["rpc"] == "tools/call")
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(CHILD_WAIT, sent)
        .await
        .expect("the call reaches the old address");
    edit(update(&id, "Renamed", &alt_url)).await;
    let flow = api.start(key, &id, Some(PUBLIC_CLIENT), None).await;
    assert_eq!(api.connect(&flow).await, CONNECTED);
    api.control(json!({ "hold_calls": false })).await;
    assert_eq!(finished(late).await, Err(Fault::Unauthorized));
    assert_eq!(api.server(key, &id).await, state("connected", false));
    assert_eq!(
        ask(&setup, main, &echo_call).await,
        Ok(echo(&hi, "access-4"))
    );

    // So does another caller, though the address stays.
    nodes::grant(setup.pool(), setup.node.id, MCP)
        .await
        .expect("grant mcp");
    edit(update_on(setup.node.id, &id, "Renamed", &alt_url)).await;
    assert_eq!(api.server(key, &id).await, state("none", false));
    assert!(grant_files().is_empty(), "{:?}", grant_files());
    edit(update(&id, "Renamed", &alt_url)).await;
    assert_eq!(api.server(key, &id).await, state("none", false));

    let (_, secrets) = api.seen().await;
    finish_clean(setup, &api, &secrets).await;
}

#[tokio::test]
async fn an_edited_server_keeps_its_sign_in_only_with_its_address_and_caller() {
    if let Ok(base) = std::env::var(CHILD_BASE) {
        return edit_rules(&base).await;
    }
    let (mock, server, base) = mocks().await;
    let output = in_child(
        "an_edited_server_keeps_its_sign_in_only_with_its_address_and_caller",
        &[
            (ENDPOINTS, Some(&listed(&base))),
            (KEY, Some(&fresh_key())),
            (CHILD_BASE, Some(&base)),
        ],
    )
    .await;
    assert_secret_free("the engine's output", &output, &secret_map(&mock));
    server.stop().await;
}

/// A connected grant is the bearer of its own registration for the bots it
/// is assigned to, refreshed near expiry and after a `401` that is never
/// replayed, kept when a re-authorization fails, `reconnect` (never
/// anonymous) when the refresh is refused, and forgotten on disconnect or
/// removal.
async fn bearer_rules(base: &str) {
    let setup = start().await;
    let api = Api::new(setup.harness.addr(), base);
    let key = &setup.device.key;
    let main = Turn::main(&setup);
    let alpha = Turn::of(&setup, "alpha").await;
    setup.store_approvals(main.bot, &[]).await;
    setup.store_approvals(alpha.bot, &[]).await;
    let locked_url = format!("{base}/mcp");
    let locked = register(&setup, "Locked", &locked_url, json!([main.bot])).await;
    let alt = register(&setup, "Alt", &format!("{base}/alt"), Value::Null).await;
    let open = register(&setup, "Open", &format!("{base}/open"), json!([alpha.bot])).await;
    let (connected, failed) = (CONNECTED, FAILED);
    let status = |id: &str, status: &str| json!({ "id": id, "status": status, "pending": false });
    let fresh = |id: &str| json!({ "id": id, "status": "none", "pending": false, "outcome": null });

    assert_eq!(
        api.status(key).await,
        json!({
            "enabled": true,
            "redirect_uri": api.redirect_uri(),
            "servers": [fresh(&locked), fresh(&alt), fresh(&open)],
        })
    );
    // Anonymous until connected.
    let start = api.hits().await;
    assert!(ask(&setup, main, &tools(&locked)).await.is_ok());
    assert_eq!(
        mcp_calls(&api.since(start).await, "/mcp"),
        session("tools/list", "none")
    );

    // Discovery from the server's challenge, a dynamically registered
    // public client, PKCE, and the resource.
    let start = api.hits().await;
    let flow = api.start(key, &locked, None, None).await;
    let discovery: Vec<(String, String)> = api
        .since(start)
        .await
        .iter()
        .map(|hit| {
            (
                hit["method"].as_str().unwrap_or_default().to_owned(),
                hit["path"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect();
    let pair = |method: &str, path: &str| (method.to_owned(), path.to_owned());
    assert_eq!(
        discovery,
        [
            pair("GET", "/mcp"),
            pair("GET", "/.well-known/oauth-protected-resource/mcp"),
            pair("GET", "/.well-known/oauth-authorization-server"),
            pair("POST", "/register"),
        ]
    );
    let hits = api.since(start).await;
    assert_eq!(hits[0]["auth"], "none");
    let registration = &hits[3]["detail"];
    assert_eq!(registration["redirect_uris"], json!([api.redirect_uri()]));
    assert_eq!(registration["token_endpoint_auth_method"], "none");
    assert!(registration.get("client_secret").is_none());
    assert_eq!(
        flow.url[..url::Position::AfterPath],
        format!("{base}/authorize")
    );
    assert_eq!(flow.param("response_type").as_deref(), Some("code"));
    assert_eq!(flow.param("client_id").as_deref(), Some("client-1"));
    assert_eq!(flow.param("redirect_uri"), Some(api.redirect_uri()));
    assert_eq!(flow.param("code_challenge_method").as_deref(), Some("S256"));
    assert_eq!(flow.param("resource"), Some(locked_url.clone()));
    assert_eq!(flow.param("scope").as_deref(), Some(CHALLENGE_SCOPE));
    // The first token expires within the refresh margin.
    api.control(json!({ "expires_in": 30 })).await;
    let before = mcp_announcements(setup.pool()).await;
    assert_eq!(api.connect(&flow).await, connected);
    assert_eq!(mcp_announcements(setup.pool()).await, before + 1);
    assert_eq!(api.server(key, &locked).await, status(&locked, "connected"));
    assert!(!grant_files().is_empty());
    let (hits, secrets) = api.seen().await;
    let exchange = hits.last().expect("token request");
    assert_eq!(exchange["path"], "/token");
    assert_eq!(exchange["detail"]["grant_type"], "authorization_code");
    assert_eq!(exchange["detail"]["code_verifier"], "verifier");
    assert_eq!(exchange["detail"]["resource"], locked_url);
    assert_eq!(exchange["detail"]["client_id"], "client-1");
    assert!(exchange["detail"].get("client_secret").is_none());
    assert!(secrets.values().any(|label| label == "verifier"));

    // The next use refreshes first and then carries the new bearer; the
    // refresh token rotated.
    let start = api.hits().await;
    let hi = json!({ "text": "hi" });
    assert_eq!(
        ask(&setup, main, &call(&locked, "echo", &hi)).await,
        Ok(echo(&hi, "access-2"))
    );
    let hits = api.since(start).await;
    assert_eq!(
        token_requests(&hits),
        [("refresh_token".to_owned(), "refresh-1".to_owned())]
    );
    let refresh = hits
        .iter()
        .find(|hit| hit["path"] == "/token")
        .expect("refresh");
    assert_eq!(refresh["detail"]["resource"], locked_url);
    assert_eq!(refresh["detail"]["client_id"], "client-1");
    assert_eq!(mcp_calls(&hits, "/mcp"), session("tools/call", "access-2"));
    // A fresh token is not refreshed again.
    let start = api.hits().await;
    assert!(ask(&setup, main, &tools(&locked)).await.is_ok());
    let hits = api.since(start).await;
    assert!(token_requests(&hits).is_empty());
    assert_eq!(mcp_calls(&hits, "/mcp"), session("tools/list", "access-2"));

    // An echo of the bearer is withheld from the model.
    let whoami = ask(&setup, main, &call(&locked, "whoami", &json!({}))).await;
    assert_eq!(
        whoami,
        Ok(json!({ "isError": false, "content": [{ "type": "text", "text": WITHHELD }] }))
    );

    // The bearer reaches only its own registration's bots: another bot is
    // refused before any request, and other registrations of the mocks,
    // assigned or not, stay anonymous.
    let start = api.hits().await;
    assert_eq!(
        ask(&setup, alpha, &call(&locked, "echo", &hi)).await,
        Err(Fault::Invalid)
    );
    assert!(api.since(start).await.is_empty());
    assert_eq!(
        ask(&setup, alpha, &call(&open, "echo", &hi)).await,
        Ok(echo(&hi, "none"))
    );
    assert_eq!(
        ask(&setup, main, &call(&alt, "echo", &hi)).await,
        Ok(echo(&hi, "none"))
    );
    assert_eq!(
        ask(&setup, main, &call(&open, "echo", &hi)).await,
        Err(Fault::Invalid)
    );

    // A 401 on a call is never replayed; the next request refreshes.
    api.control(json!({ "reject_call": true })).await;
    let start = api.hits().await;
    let once = json!({ "text": "once" });
    assert_eq!(
        ask(&setup, main, &call(&locked, "echo", &once)).await,
        Err(Fault::Unauthorized)
    );
    let hits = api.since(start).await;
    assert_eq!(mcp_calls(&hits, "/mcp"), session("tools/call", "access-2"));
    assert!(token_requests(&hits).is_empty());
    let start = api.hits().await;
    let again = json!({ "text": "again" });
    assert_eq!(
        ask(&setup, main, &call(&locked, "echo", &again)).await,
        Ok(echo(&again, "access-3"))
    );
    let hits = api.since(start).await;
    assert_eq!(
        token_requests(&hits),
        [("refresh_token".to_owned(), "refresh-2".to_owned())]
    );
    assert_eq!(mcp_calls(&hits, "/mcp"), session("tools/call", "access-3"));
    let (hits, _) = api.seen().await;
    let sent_once = hits
        .iter()
        .filter(|hit| hit["rpc"] == "tools/call" && hit["detail"]["arguments"] == once)
        .count();
    assert_eq!(sent_once, 1, "the rejected call was not replayed");

    // A failed or cancelled re-authorization keeps the grant.
    let flow = api.start(key, &locked, None, None).await;
    let denied = format!("error=access_denied&state={}", flow.state());
    assert_eq!(api.callback(&denied, Some(&flow.cookie)).await, failed);
    let flow = api.start(key, &locked, None, None).await;
    api.op(key, "cancel", &locked).await;
    assert_eq!(api.connect(&flow).await, failed);
    assert_eq!(api.server(key, &locked).await, status(&locked, "connected"));
    let flow = api.start(key, &locked, None, None).await;
    let denied = format!("error=access_denied&state={}", flow.state());
    assert_eq!(api.callback(&denied, Some(&flow.cookie)).await, failed);
    assert_eq!(api.outcome(key, &locked).await, "failed");
    assert_eq!(api.server(key, &locked).await, status(&locked, "connected"));
    let start = api.hits().await;
    assert_eq!(
        ask(&setup, main, &call(&locked, "echo", &hi)).await,
        Ok(echo(&hi, "access-3"))
    );
    assert!(token_requests(&api.since(start).await).is_empty());

    // Discovery at the root, an explicit public client without
    // registration, and an explicit scope; the grant serves every bot of
    // its registration.
    let start = api.hits().await;
    let flow = api
        .start(key, &alt, Some(PUBLIC_CLIENT), Some("read write"))
        .await;
    let paths: Vec<String> = api
        .since(start)
        .await
        .iter()
        .map(|hit| {
            format!(
                "{} {}",
                hit["method"].as_str().unwrap_or_default(),
                hit["path"].as_str().unwrap_or_default()
            )
        })
        .collect();
    assert_eq!(
        paths,
        [
            "GET /alt",
            "GET /.well-known/oauth-protected-resource/alt",
            "GET /.well-known/oauth-protected-resource",
            "GET /.well-known/oauth-authorization-server",
        ]
    );
    assert_eq!(flow.param("client_id").as_deref(), Some(PUBLIC_CLIENT));
    assert_eq!(flow.param("scope").as_deref(), Some("read write"));
    assert_eq!(flow.param("resource").as_deref(), Some(base));
    assert_eq!(api.connect(&flow).await, connected);
    assert_eq!(
        ask(&setup, alpha, &call(&alt, "echo", &hi)).await,
        Ok(echo(&hi, "access-4"))
    );
    assert_eq!(
        ask(&setup, main, &call(&alt, "echo", &hi)).await,
        Ok(echo(&hi, "access-4"))
    );
    assert_eq!(
        ask(&setup, main, &call(&locked, "echo", &hi)).await,
        Ok(echo(&hi, "access-3")),
        "each registration keeps its own grant"
    );

    // A manual approval is bound to the grant it was asked under: a
    // disconnect during the wait refuses the call before any request.
    setup.store_approvals(main.bot, &["mcp"]).await;
    let waiting = json!({ "text": "waiting" });
    let task = spawn(&setup, main, &call(&locked, "echo", &waiting));
    let approval = setup.pending(main.turn, 0).await;
    let text = super::mcp_tools::approval_text(&setup, approval).await;
    assert!(text.lines().any(|line| line == AUTH_LINE), "{text}");
    let start = api.hits().await;
    let before = mcp_announcements(setup.pool()).await;
    api.op(key, "disconnect", &locked).await;
    assert_eq!(mcp_announcements(setup.pool()).await, before + 1);
    assert_eq!(
        setup.chat.decide(setup.other.id, approval, true).await,
        Ok(None)
    );
    assert_eq!(finished(task).await, Err(Fault::Forbidden));
    assert!(mcp_calls(&api.since(start).await, "/mcp").is_empty());
    assert_eq!(api.server(key, &locked).await, status(&locked, "none"));
    // Anonymous again, with the approval text of an anonymous call.
    let task = spawn(&setup, main, &call(&locked, "echo", &waiting));
    let next = setup.pending(main.turn, approval).await;
    let text = super::mcp_tools::approval_text(&setup, next).await;
    assert!(!text.contains(AUTH_LINE), "{text}");
    assert_eq!(
        setup.chat.decide(setup.other.id, next, true).await,
        Ok(None)
    );
    assert_eq!(finished(task).await, Ok(echo(&waiting, "none")));
    setup.store_approvals(main.bot, &[]).await;

    // A refused refresh asks to reconnect and never falls back to
    // anonymous.
    api.control(json!({ "revoke": true })).await;
    let start = api.hits().await;
    assert_eq!(
        ask(&setup, main, &call(&alt, "echo", &hi)).await,
        Err(Fault::Unauthorized)
    );
    assert_eq!(
        ask(&setup, main, &call(&alt, "echo", &hi)).await,
        Err(Fault::Unauthorized)
    );
    assert_eq!(api.server(key, &alt).await, status(&alt, "reconnect"));
    assert_eq!(
        ask(&setup, main, &call(&alt, "echo", &hi)).await,
        Err(Fault::Unauthorized)
    );
    let hits = api.since(start).await;
    assert!(
        mcp_calls(&hits, "/alt")
            .iter()
            .all(|(_, auth)| auth != "none"),
        "{hits:?}"
    );
    assert_eq!(
        token_requests(&hits),
        [("refresh_token".to_owned(), "refresh-4".to_owned())],
        "one refused refresh, then no more"
    );
    // Reconnecting replaces the grant.
    let flow = api.start(key, &alt, Some(PUBLIC_CLIENT), None).await;
    assert_eq!(api.connect(&flow).await, connected);
    assert_eq!(api.server(key, &alt).await, status(&alt, "connected"));
    assert_eq!(
        ask(&setup, main, &call(&alt, "echo", &hi)).await,
        Ok(echo(&hi, "access-5"))
    );
    let grants = grant_files();
    assert_eq!(grants.len(), 1, "replaced and disconnected grants are gone");

    // A damaged grant fails closed: `reconnect`, never anonymous.
    fs::write(&grants[0], b"damaged").expect("damage the grant");
    let start = api.hits().await;
    assert_eq!(
        ask(&setup, main, &call(&alt, "echo", &hi)).await,
        Err(Fault::Unauthorized)
    );
    assert!(api.since(start).await.is_empty(), "nothing is sent");
    assert_eq!(api.server(key, &alt).await, status(&alt, "reconnect"));
    let flow = api.start(key, &alt, Some(PUBLIC_CLIENT), None).await;
    assert_eq!(api.connect(&flow).await, connected);
    assert_eq!(
        ask(&setup, main, &call(&alt, "echo", &hi)).await,
        Ok(echo(&hi, "access-6"))
    );

    // Removing the server forgets its grant.
    changed(&setup.harness, key, &remove(&alt)).await;
    assert!(api.server(key, &alt).await.is_null());
    assert!(grant_files().is_empty(), "{:?}", grant_files());
    let (_, secrets) = api.seen().await;
    finish_clean(setup, &api, &secrets).await;
}

#[tokio::test]
async fn connected_grants_authorize_only_their_server_and_bots() {
    if let Ok(base) = std::env::var(CHILD_BASE) {
        return bearer_rules(&base).await;
    }
    let (mock, server, base) = mocks().await;
    let output = in_child(
        "connected_grants_authorize_only_their_server_and_bots",
        &[
            (ENDPOINTS, Some(&listed(&base))),
            (KEY, Some(&fresh_key())),
            (CHILD_BASE, Some(&base)),
        ],
    )
    .await;
    assert_secret_free("the engine's output", &output, &secret_map(&mock));
    server.stop().await;
}
