//! HTTP routes and request hardening.
//!
//! Routes: `/healthz` (readiness), `POST /api/pair`, `GET`/`POST /api/bots`,
//! `POST /api/nodes/pair` (see [`crate::api`]), `GET /api/nodes` and
//! `POST /api/nodes/{id}/scopes` (see [`crate::nodes`]), `GET /ws` (see
//! [`crate::socket`]),
//! `GET /api/nodes/{id}/screen` (see [`crate::viewer`]), `GET /api/devices`
//! and `POST /api/devices/{id}/revoke` (see [`crate::api`]), `GET`/`POST
//! /api/telemetry` and `POST /api/telemetry/report` (see
//! [`crate::telemetry`]), `GET /api/hosted`, `POST /api/hosted/login`, and
//! `POST /api/hosted/logout` (see [`crate::hosted`]), `GET /api/ai`,
//! `POST /api/ai/accounts`, `POST /api/ai/rename`, `POST /api/ai/settings`,
//! and `POST /api/ai/remove` (see [`crate::ai::data`]), `POST /api/ai/login`
//! (see [`crate::ai::login`]), `POST /api/ai/cancel` (see
//! [`crate::chat`]), the node link
//! `GET /node` (see [`crate::nodes`]), and, when the web UI is loaded, `GET /`
//! and `GET /assets/{name}` (see [`crate::web`]). Every HTTP response
//! carries restrictive security headers and no CORS headers, so browsers
//! keep the default same-origin policy; only the UI responses set their own
//! `Cache-Control` and content security policy. Only the JSON `POST` routes
//! accept a request body, bounded by [`MAX_JSON_BYTES`]. The API, socket,
//! and UI routes take no query string (credentials never travel in URLs);
//! the API and socket routes refuse browser requests whose `Origin` is not
//! the engine's own; the node link refuses every request that carries an
//! `Origin`, since nodes are never browsers.

use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::{MatchedPath, Request, State};
use axum::http::header::{self, HeaderMap, HeaderName, HeaderValue};
use axum::http::{Method, StatusCode, Uri};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use sqlx::PgPool;

use crate::ai::{self, Ai};
use crate::auth::Auth;
use crate::channels::{self, Channels};
use crate::chat::Chat;
use crate::config::ApprovalMode;
use crate::events::Events;
use crate::hosted::Hosted;
use crate::ingress::{self, ClientAddr};
use crate::nodes::Hub;
use crate::telemetry::Telemetry;
use crate::web::WebAssets;
use crate::{Fault, api, chat, db, hosted, nodes, socket, telemetry, viewer};

/// Longest accepted request target (path plus query), in bytes.
pub const MAX_URI_LEN: usize = 2048;
/// Largest accepted JSON request body, in bytes.
pub const MAX_JSON_BYTES: usize = 1024;
/// Largest accepted JSON request body of `POST /api/channels`, in bytes:
/// the largest stored configuration fits twice.
pub const MAX_CHANNELS_BYTES: usize = 128 * 1024;
/// Upper bound for handling one request.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// Upper bound for `POST /api/channels`, which checks new secrets with the
/// chat platform.
pub const CHANNELS_TIMEOUT: Duration = Duration::from_secs(60);
/// Upper bound for the database round trip of a readiness check.
pub const HEALTH_DB_TIMEOUT: Duration = Duration::from_secs(2);

const SECURITY_HEADERS: [(HeaderName, &str); 4] = [
    (header::CACHE_CONTROL, "no-store"),
    (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    (
        header::CONTENT_SECURITY_POLICY,
        "default-src 'none'; frame-ancestors 'none'",
    ),
    (header::REFERRER_POLICY, "no-referrer"),
];

/// Routes that accept a JSON body with `POST`, besides
/// `/api/nodes/{id}/scopes` and `/api/devices/{id}/revoke`.
const JSON_ROUTES: &[&str] = &[
    "/api/pair",
    "/api/bots",
    "/api/nodes/pair",
    "/api/telemetry",
    "/api/telemetry/report",
    "/api/hosted/login",
    "/api/hosted/logout",
    "/api/ai/accounts",
    "/api/ai/rename",
    "/api/ai/settings",
    "/api/ai/remove",
    "/api/ai/login",
    "/api/ai/cancel",
    "/api/chat/history",
];

/// Shared state of the HTTP layer.
#[derive(Clone)]
pub struct AppState {
    pub(crate) pool: PgPool,
    pub(crate) auth: Auth,
    pub(crate) events: Events,
    pub(crate) chat: Chat,
    pub(crate) nodes: Hub,
    /// Runs the vendor CLIs of the AI account profiles.
    pub(crate) ai: Ai,
    /// In-progress AI account logins, held in memory only.
    pub(crate) logins: ai::login::Logins,
    /// Linked chat channels; none unless configured.
    pub channels: Channels,
    /// Optional hosted login and push; unconfigured by default.
    pub hosted: Hosted,
    /// Usage and crash reporting; never transmits unless configured.
    pub telemetry: Telemetry,
    web: Option<WebAssets>,
}

impl AppState {
    /// State for tests: bots answer with the stored provider (implicitly
    /// `echo`), and the AI profile root is never written unless an account
    /// is used.
    pub fn new(pool: PgPool) -> Self {
        Self::with_ai(
            pool,
            Ai::new(std::env::temp_dir().join("croffle-ai-unused")),
        )
    }

    /// The node hub that routes actions and screen streams to connected
    /// nodes.
    pub fn nodes(&self) -> &Hub {
        &self.nodes
    }

    /// State whose AI accounts run under `ai`, for example
    /// [`Ai::from_env`], in [`ApprovalMode::Auto`]. Channels, hosted push,
    /// and telemetry start unconfigured.
    pub fn with_ai(pool: PgPool, ai: Ai) -> Self {
        let events = Events::new(pool.clone());
        let nodes = Hub::default();
        Self {
            auth: Auth::new(pool.clone()),
            chat: Chat::new(pool.clone(), events.clone(), ai.clone(), nodes.clone()),
            events,
            nodes,
            ai,
            logins: ai::login::Logins::default(),
            channels: Channels::default(),
            hosted: Hosted::default(),
            telemetry: Telemetry::default(),
            web: None,
            pool,
        }
    }

    /// The same state, deciding new gated actions by `mode` instead of the
    /// default [`ApprovalMode::Auto`].
    #[must_use]
    pub fn with_approval_mode(self, mode: ApprovalMode) -> Self {
        Self {
            chat: self.chat.with_approval_mode(mode),
            ..self
        }
    }

    /// The same state, also serving the web UI `web`.
    #[must_use]
    pub fn with_web(self, web: WebAssets) -> Self {
        Self {
            web: Some(web),
            ..self
        }
    }
}

/// Builds the engine's HTTP application.
pub fn router(state: AppState) -> Router {
    let guarded = Router::new()
        .route("/api/pair", post(api::pair).fallback(method_not_allowed))
        .route(
            "/api/bots",
            get(api::bots)
                .post(api::create_bot)
                .fallback(method_not_allowed),
        )
        .route("/api/nodes", get(nodes::list).fallback(method_not_allowed))
        .route(
            "/api/nodes/pair",
            post(api::pair_node).fallback(method_not_allowed),
        )
        .route(
            "/api/nodes/{id}/scopes",
            post(nodes::set_scopes).fallback(method_not_allowed),
        )
        .route(
            "/api/nodes/{id}/screen",
            get(viewer::upgrade).fallback(method_not_allowed),
        )
        .route(
            "/api/devices",
            get(api::devices).fallback(method_not_allowed),
        )
        .route(
            "/api/devices/{id}/revoke",
            post(api::revoke_device).fallback(method_not_allowed),
        )
        .route(
            "/api/chat/history",
            post(api::chat_history).fallback(method_not_allowed),
        )
        .route(
            "/api/telemetry",
            get(telemetry::get)
                .post(telemetry::set)
                .fallback(method_not_allowed),
        )
        .route(
            "/api/telemetry/report",
            post(telemetry::report).fallback(method_not_allowed),
        )
        .route(
            "/api/hosted",
            get(hosted::status).fallback(method_not_allowed),
        )
        .route(
            "/api/hosted/login",
            post(hosted::login).fallback(method_not_allowed),
        )
        .route(
            "/api/hosted/logout",
            post(hosted::logout).fallback(method_not_allowed),
        )
        .route("/api/ai", get(ai::data::list).fallback(method_not_allowed))
        .route(
            "/api/ai/accounts",
            post(ai::data::create).fallback(method_not_allowed),
        )
        .route(
            "/api/ai/rename",
            post(ai::data::rename).fallback(method_not_allowed),
        )
        .route(
            "/api/ai/settings",
            post(ai::data::settings).fallback(method_not_allowed),
        )
        .route(
            "/api/ai/remove",
            post(ai::data::remove).fallback(method_not_allowed),
        )
        .route(
            "/api/ai/login",
            post(ai::login::handle).fallback(method_not_allowed),
        )
        .route(
            "/api/ai/cancel",
            post(chat::cancel).fallback(method_not_allowed),
        )
        .route(
            "/api/channels",
            get(channels::api::get)
                .post(channels::api::post)
                .fallback(method_not_allowed),
        )
        .route("/ws", get(socket::upgrade).fallback(method_not_allowed))
        .route_layer(middleware::from_fn(guard));
    let machines = Router::new()
        .route("/node", get(nodes::upgrade).fallback(method_not_allowed))
        .route(
            "/hooks/{id}",
            post(channels::webhook::receive).fallback(method_not_allowed),
        )
        .route_layer(middleware::from_fn(machine_guard));
    let mut app = Router::new()
        .route("/healthz", get(healthz).fallback(method_not_allowed))
        .merge(guarded)
        .merge(machines);
    if let Some(web) = state.web.clone() {
        let assets = web.clone();
        app = app
            .route(
                "/",
                get(move |uri: Uri| std::future::ready(web.index(&uri)))
                    .fallback(method_not_allowed),
            )
            .route(
                "/assets/{name}",
                get(move |uri: Uri| std::future::ready(assets.asset(&uri)))
                    .fallback(method_not_allowed),
            );
    }
    app.fallback(not_found)
        .layer(middleware::from_fn(harden))
        .layer(middleware::from_fn(access_log))
        .with_state(state)
}

/// Checks shared by the API and socket routes: no query string, and a
/// browser `Origin`, when present, equal to the engine's own origin.
async fn guard(request: Request, next: Next) -> Response {
    if request.uri().query().is_some() {
        return fault(Fault::Invalid);
    }
    let same = request
        .extensions()
        .get::<ClientAddr>()
        .is_some_and(|client| same_origin(request.headers(), client));
    if !same {
        return fault(Fault::Forbidden);
    }
    next.run(request).await
}

/// Checks of the node link and webhook deliveries: no query string and no
/// `Origin` at all, so no web page can open a node connection or deliver a
/// webhook.
async fn machine_guard(request: Request, next: Next) -> Response {
    if request.uri().query().is_some() {
        return fault(Fault::Invalid);
    }
    if request.headers().contains_key(header::ORIGIN) {
        return fault(Fault::Forbidden);
    }
    next.run(request).await
}

/// Whether the request carries no `Origin` (a non-browser client) or
/// exactly one that names the origin the request was sent to: the scheme
/// the client used (HTTPS only when the trusted proxy says so) and the
/// `Host` authority, with default ports normalized. `Origin: null`, opaque,
/// malformed, or duplicated values are refused.
pub(crate) fn same_origin(headers: &HeaderMap, client: &ClientAddr) -> bool {
    let mut origins = headers.get_all(header::ORIGIN).iter();
    let Some(origin) = origins.next() else {
        return true;
    };
    if origins.next().is_some() {
        return false;
    }
    let mut hosts = headers.get_all(header::HOST).iter();
    let (Some(host), None) = (hosts.next(), hosts.next()) else {
        return false;
    };
    let (Ok(origin), Ok(host)) = (origin.to_str(), host.to_str()) else {
        return false;
    };
    if host.is_empty() || host.contains(['/', '\\', '@', '?', '#']) {
        return false;
    }
    let scheme = if client.https() { "https" } else { "http" };
    let (Ok(claimed), Ok(own)) = (
        url::Url::parse(origin),
        url::Url::parse(&format!("{scheme}://{host}")),
    ) else {
        return false;
    };
    // Browsers send the canonical serialization; anything else (a path,
    // credentials, upper case, an explicit default port) is not an origin.
    let claimed = claimed.origin();
    claimed.is_tuple() && claimed.ascii_serialization() == origin && claimed == own.origin()
}

/// Readiness: 200 only when the database answers within
/// [`HEALTH_DB_TIMEOUT`]. The endpoint takes no input.
async fn healthz(State(state): State<AppState>, uri: Uri) -> Response {
    if uri.query().is_some() {
        return json(StatusCode::BAD_REQUEST, r#"{"error":"bad_request"}"#);
    }
    match db::ping(&state.pool, HEALTH_DB_TIMEOUT).await {
        Ok(()) => json(StatusCode::OK, r#"{"status":"ok"}"#),
        Err(failure) => {
            tracing::warn!(
                db.kind = failure.kind(),
                db.sqlstate = failure.sqlstate(),
                "database readiness check failed"
            );
            json(
                StatusCode::SERVICE_UNAVAILABLE,
                r#"{"status":"unavailable"}"#,
            )
        }
    }
}

async fn method_not_allowed() -> Response {
    json(
        StatusCode::METHOD_NOT_ALLOWED,
        r#"{"error":"method_not_allowed"}"#,
    )
}

async fn not_found() -> Response {
    json(StatusCode::NOT_FOUND, r#"{"error":"not_found"}"#)
}

/// Responds with the JSON body `{"error":"<code>"}` and the status that
/// matches `fault`.
pub(crate) fn fault(fault: Fault) -> Response {
    match fault {
        Fault::Invalid => json(StatusCode::BAD_REQUEST, r#"{"error":"invalid"}"#),
        Fault::Unauthorized => json(StatusCode::UNAUTHORIZED, r#"{"error":"unauthorized"}"#),
        Fault::Forbidden => json(StatusCode::FORBIDDEN, r#"{"error":"forbidden"}"#),
        Fault::Limited => json(StatusCode::TOO_MANY_REQUESTS, r#"{"error":"limited"}"#),
        Fault::Conflict => json(StatusCode::CONFLICT, r#"{"error":"conflict"}"#),
        Fault::Unavailable => json(
            StatusCode::SERVICE_UNAVAILABLE,
            r#"{"error":"unavailable"}"#,
        ),
    }
}

/// Responds with a fixed JSON document.
pub(crate) fn json(status: StatusCode, body: impl Into<axum::body::Body>) -> Response {
    (
        status,
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        )],
        body.into(),
    )
        .into_response()
}

/// Rejects oversized targets and request bodies (except on the JSON `POST`
/// routes, which read at most [`MAX_JSON_BYTES`]), bounds handling time,
/// and adds the security headers to every response.
async fn harden(request: Request, next: Next) -> Response {
    let mut response = if request
        .uri()
        .path_and_query()
        .is_some_and(|target| target.as_str().len() > MAX_URI_LEN)
    {
        json(StatusCode::URI_TOO_LONG, r#"{"error":"uri_too_long"}"#)
    } else if declares_body(&request) && !accepts_body(&request) {
        json(
            StatusCode::PAYLOAD_TOO_LARGE,
            r#"{"error":"payload_too_large"}"#,
        )
    } else {
        match tokio::time::timeout(REQUEST_TIMEOUT, next.run(request)).await {
            Ok(response) => response,
            Err(_) => json(StatusCode::SERVICE_UNAVAILABLE, r#"{"error":"timeout"}"#),
        }
    };
    add_security_headers(&mut response);
    response
}

/// Adds every security header the handler did not set itself; only the web
/// UI sets its own `Cache-Control` and content security policy.
fn add_security_headers(response: &mut Response) {
    let headers = response.headers_mut();
    for (name, value) in SECURITY_HEADERS {
        if !headers.contains_key(&name) {
            headers.insert(name, HeaderValue::from_static(value));
        }
    }
}

/// Response for a request the ingress policy denies: the same for every
/// reason, with the security headers of every other response.
pub(crate) fn forbidden() -> Response {
    let mut response = json(StatusCode::FORBIDDEN, r#"{"error":"forbidden"}"#);
    add_security_headers(&mut response);
    response
}

/// Whether `request` is a `POST` to a JSON route whose declared length, if
/// any, fits [`MAX_JSON_BYTES`]. Chunked bodies are bounded while reading.
fn accepts_body(request: &Request) -> bool {
    request.method() == Method::POST
        && json_route(request.uri().path())
        && request
            .headers()
            .get_all(header::CONTENT_LENGTH)
            .iter()
            .all(|value| {
                value
                    .to_str()
                    .ok()
                    .filter(|length| length.bytes().all(|b| b.is_ascii_digit()))
                    .and_then(|length| length.parse::<usize>().ok())
                    .is_some_and(|length| length <= MAX_JSON_BYTES)
            })
}

/// Whether `path` is a route that takes a JSON body.
fn json_route(path: &str) -> bool {
    let numbered = |prefix: &str, suffix: &str| {
        path.strip_prefix(prefix)
            .and_then(|rest| rest.strip_suffix(suffix))
            .is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
    };
    JSON_ROUTES.contains(&path)
        || numbered("/api/nodes/", "/scopes")
        || numbered("/api/devices/", "/revoke")
}

fn declares_body(request: &Request) -> bool {
    let headers = request.headers();
    headers.contains_key(header::TRANSFER_ENCODING)
        || headers
            .get_all(header::CONTENT_LENGTH)
            .iter()
            .any(|value| value.as_bytes() != b"0")
}

/// Logs one line per request with the method, the matched route template
/// (never the raw path or query), the status, and the latency.
async fn access_log(request: Request, next: Next) -> Response {
    let method = method_label(request.method());
    let route = request.extensions().get::<MatchedPath>().cloned();
    let started = Instant::now();
    let response = next.run(request).await;
    let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    tracing::info!(
        http.method = method,
        http.route = route.as_ref().map_or("<unmatched>", MatchedPath::as_str),
        http.status = response.status().as_u16(),
        latency_ms,
        "request"
    );
    response
}

/// Standard methods are logged by name; extension methods are client
/// controlled and logged only as `OTHER`.
pub(crate) fn method_label(method: &Method) -> &'static str {
    match *method {
        Method::GET => "GET",
        Method::HEAD => "HEAD",
        Method::POST => "POST",
        Method::PUT => "PUT",
        Method::DELETE => "DELETE",
        Method::PATCH => "PATCH",
        Method::OPTIONS => "OPTIONS",
        Method::TRACE => "TRACE",
        Method::CONNECT => "CONNECT",
        _ => "OTHER",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handlers_may_set_their_own_cache_and_policy() {
        let mut own = Response::new(axum::body::Body::empty());
        own.headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("max-age=1"));
        add_security_headers(&mut own);
        assert_eq!(own.headers()[header::CACHE_CONTROL], "max-age=1");
        assert_eq!(own.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        let mut plain = Response::new(axum::body::Body::empty());
        add_security_headers(&mut plain);
        for (name, value) in SECURITY_HEADERS {
            assert_eq!(plain.headers()[&name], value);
        }
    }

    #[test]
    fn extension_methods_are_not_logged_verbatim() {
        let custom = Method::from_bytes(b"EXFILTRATE").expect("valid extension method token");
        assert_eq!(method_label(&custom), "OTHER");
        assert_eq!(method_label(&Method::PATCH), "PATCH");
    }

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
        let peer = std::net::IpAddr::from([127, 0, 0, 1]);
        policy
            .admit(peer, &Method::GET, &Uri::from_static("/"), &mut headers)
            .expect("admitted")
    }

    fn origin_allowed(host: Option<&str>, origins: &[&str], https: bool) -> bool {
        let mut headers = HeaderMap::new();
        if let Some(host) = host {
            headers.insert(header::HOST, HeaderValue::from_str(host).expect("valid"));
        }
        for origin in origins {
            headers.append(
                header::ORIGIN,
                HeaderValue::from_str(origin).expect("valid"),
            );
        }
        same_origin(&headers, &client(https))
    }

    #[test]
    fn origin_must_be_the_engines_own() {
        let host = Some("localhost:8080");
        assert!(origin_allowed(host, &[], false), "non-browser clients");
        assert!(origin_allowed(host, &["http://localhost:8080"], false));
        assert!(origin_allowed(
            Some("LOCALHOST:8080"),
            &["http://localhost:8080"],
            false
        ));
        assert!(origin_allowed(
            Some("engine.example.com"),
            &["https://engine.example.com"],
            true
        ));
        assert!(origin_allowed(
            Some("engine.example.com:443"),
            &["https://engine.example.com"],
            true
        ));
        for bad in [
            "null",
            "https://localhost:8080",
            "http://localhost:8081",
            "http://localhost",
            "http://evil.example.com",
            "http://localhost:8080/",
            "http://user@localhost:8080",
            "HTTP://localhost:8080",
            "file://localhost:8080",
            "",
        ] {
            assert!(!origin_allowed(host, &[bad], false), "{bad}");
        }
        assert!(!origin_allowed(
            host,
            &["http://localhost:8080", "http://localhost:8080"],
            false
        ));
        assert!(!origin_allowed(None, &["http://localhost:8080"], false));
        assert!(!origin_allowed(
            Some("localhost:8080@evil.example.com"),
            &["http://evil.example.com"],
            false
        ));
        // The scheme comes from the trusted proxy, not from the Origin.
        assert!(!origin_allowed(
            Some("engine.example.com"),
            &["https://engine.example.com"],
            false
        ));
    }

    #[test]
    fn only_json_routes_accept_bounded_bodies() {
        let req = |method: Method, uri: &str, length: Option<&str>| {
            let mut builder = Request::builder().method(method).uri(uri);
            if let Some(length) = length {
                builder = builder.header(header::CONTENT_LENGTH, length);
            }
            builder
                .body(axum::body::Body::empty())
                .expect("test request is well formed")
        };
        assert!(accepts_body(&req(Method::POST, "/api/pair", Some("1024"))));
        assert!(accepts_body(&req(
            Method::POST,
            "/api/nodes/pair",
            Some("2")
        )));
        assert!(!accepts_body(&req(
            Method::GET,
            "/api/nodes/pair",
            Some("2")
        )));
        assert!(!accepts_body(&req(
            Method::POST,
            "/api/nodes/pair/",
            Some("2")
        )));
        assert!(accepts_body(&req(Method::POST, "/api/bots", None)));
        assert!(!accepts_body(&req(Method::POST, "/api/pair", Some("1025"))));
        assert!(!accepts_body(&req(Method::POST, "/api/pair", Some("+1"))));
        assert!(!accepts_body(&req(Method::GET, "/api/bots", Some("1"))));
        assert!(!accepts_body(&req(Method::POST, "/healthz", Some("1"))));
        assert!(!accepts_body(&req(Method::POST, "/api/pair/", Some("1"))));
            ("/api/channels", MAX_CHANNELS_BYTES),
            (
                "/hooks/0123456789abcdef0123456789abcdef",
                channels::webhook::MAX_BYTES,
            ),
        for path in [
            "/api/telemetry",
            "/api/telemetry/report",
            "/api/hosted/login",
            "/api/hosted/logout",
            "/api/ai/accounts",
            "/api/ai/rename",
            "/api/ai/settings",
            "/api/ai/remove",
            "/api/ai/login",
            "/api/ai/cancel",
        ] {
            assert!(
                accepts_body(&req(Method::POST, path, Some("1024"))),
                "{path}"
            );
            assert!(
                !accepts_body(&req(Method::POST, path, Some("1025"))),
                "{path}"
            );
            assert!(!accepts_body(&req(Method::GET, path, Some("1"))), "{path}");
        }
        for path in [
            "/api/hosted",
            "/api/telemetry/",
            "/api/hosted/login/",
            "/api/ai",
            "/api/ai/",
            "/api/ai/login/",
            "/api/ai/accounts/1",
        ] {
            assert!(!accepts_body(&req(Method::POST, path, Some("1"))), "{path}");
        }
        assert!(accepts_body(&req(
            Method::POST,
            "/api/nodes/12/scopes",
            Some("1024")
        )));
        assert!(!accepts_body(&req(
            Method::POST,
            "/api/nodes/12/scopes",
            Some("1025")
        )));
        for path in [
            "/api/nodes//scopes",
            "/api/nodes/x/scopes",
            "/api/nodes/1/2/scopes",
            "/api/nodes/1/screen",
            "/api/nodes",
            "/node",
            "/hooks/0123456789abcdef",
            "/hooks/0123456789abcdef0123456789abcdef/",
        ] {
            assert!(!accepts_body(&req(Method::POST, path, Some("1"))), "{path}");
        }
        assert!(!accepts_body(&req(
            Method::GET,
            "/api/nodes/12/scopes",
            Some("1")
        )));
        assert!(accepts_body(&req(
            Method::POST,
            "/api/devices/3/revoke",
            Some("2")
        )));
        for path in [
            "/api/devices",
            "/api/devices//revoke",
            "/api/devices/-1/revoke",
            "/api/devices/3/revoke/",
            "/",
            "/assets/index.js",
        ] {
            assert!(!accepts_body(&req(Method::POST, path, Some("2"))), "{path}");
        }
    }

    #[test]
    fn body_detection() {
        let req = |headers: &[(HeaderName, &str)]| {
            let mut builder = Request::builder().uri("/healthz");
            for (name, value) in headers {
                builder = builder.header(name, *value);
            }
            builder
                .body(axum::body::Body::empty())
                .expect("test request is well formed")
        };
        assert!(!declares_body(&req(&[])));
        assert!(!declares_body(&req(&[(header::CONTENT_LENGTH, "0")])));
        assert!(declares_body(&req(&[(header::CONTENT_LENGTH, "1")])));
        assert!(declares_body(&req(&[(header::CONTENT_LENGTH, "00")])));
        assert!(declares_body(&req(&[(
            header::TRANSFER_ENCODING,
            "chunked"
        )])));
    }
}
