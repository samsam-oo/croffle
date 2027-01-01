//! HTTP bootstrap, external protocols, static documents and RPC upgrades.
//!
//! Paired app operations use `/rpc`; interactive media uses `/rpc/media`.
//! HTTP remains only for readiness, pairing and version bootstrap, peer
//! exchanges, external OAuth/MCP/webhooks and the web application's documents.
//! Every response receives restrictive security headers. Browser-facing
//! entry points enforce same-origin requests; machine entry points refuse
//! browser origins. Request limits use only the admitted client address,
//! never untrusted forwarding headers.

use std::ops::Deref;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::ai::state::AiState;
use crate::db::PgPool;
use axum::Router;
use axum::extract::{MatchedPath, Request, State};
use axum::http::header;
use axum::http::{Method, StatusCode, Uri};
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::routing::{get, post};

use crate::accounts::{Accounts, Live, Registry, Workspaces as _};
use crate::ai::{self, Ai};
use crate::channels::{self, Channels};
use crate::chat::Chat;
use crate::config::ApprovalMode;
use crate::events::Events;
use crate::ingress::{self, ClientAddr};
use crate::nodes::Hub;
use crate::notifications::Notifications;
use crate::services::Services;
use crate::state::Base;
use crate::telemetry::Telemetry;
use crate::web::{self, WebAssets};
use crate::{Fault, api, chat, connect, db, federation, mcp, nodes, people, vault, viewer};

pub use croffle_engine_core::http::*;

/// One shared room AI call plus database and host requests.
pub const PEOPLE_TIMEOUT: Duration = people::AI_TIMEOUT.saturating_add(Duration::from_secs(30));
/// Upper bound for ChatTreeChange: Organize waits for one helper run
/// ([`Ai::assist`]) besides its own work.
pub const TREE_TIMEOUT: Duration = ai::assist::DEADLINE.saturating_add(REQUEST_TIMEOUT);
/// Upper bound for ChatRewind, which waits for a running reply to stop,
/// and ChatFork, which may copy a long chat.
pub const BRANCH_TIMEOUT: Duration = chat::rewind::STOP_WAIT.saturating_add(REQUEST_TIMEOUT);
/// Upper bound for Manage, which runs one approved request
/// within its own domain bound, at most [`TREE_TIMEOUT`], besides its own
/// work.
pub const MANAGE_TIMEOUT: Duration = TREE_TIMEOUT.saturating_add(REQUEST_TIMEOUT);
const _: () = assert!(
    TREE_TIMEOUT.as_secs() >= MCP_OAUTH_TIMEOUT.as_secs()
        && TREE_TIMEOUT.as_secs() >= INTEGRATIONS_TIMEOUT.as_secs()
        && TREE_TIMEOUT.as_secs() >= CHANNELS_TIMEOUT.as_secs()
);
/// Upper bound for `POST /mcp`, whose `ask` tool waits for one chat turn
/// besides its own work. The turn goes on when the request ends.
pub const CONNECT_TIMEOUT: Duration = connect::ASK_TIMEOUT.saturating_add(REQUEST_TIMEOUT);
/// Upper bound for VaultChange: listing the items of a vault takes a
/// password manager up to 60 seconds, and a node may add its share, besides
/// the request's own work.
pub const VAULT_TIMEOUT: Duration = Duration::from_secs(60)
    .saturating_add(vault::providers::LINK)
    .saturating_add(REQUEST_TIMEOUT);
/// Upper bound for the database round trip of a readiness check.
pub const HEALTH_DB_TIMEOUT: Duration = Duration::from_secs(2);

/// Shared state of the HTTP and RPC entry points.
#[derive(Clone)]
pub struct AppState {
    // Only the entry state keeps the registry alive, never the states
    // registered in it or held by its workers.
    registry: Option<Arc<Registry>>,
    services: Services,
    /// What rooms show without storing it, shared by all accounts.
    pub live: people::live::Live,
    /// Whether a room sees the reply of a bot grow. Else it only sees that the
    /// bot answers.
    pub stream_answers: bool,
    /// Links to other servers and from them, used by the listener's state.
    pub(crate) links: federation::link::Links,
    pub(crate) chat: Chat,
    /// Runs the vendor CLIs of the AI account profiles.
    pub(crate) ai: Ai,
    /// In-progress AI account logins, held in memory only.
    pub(crate) logins: ai::login::Logins,
    /// Linked chat channels; none unless configured.
    pub channels: Channels,
    /// Optional Apple and Web Push notifications; unconfigured by default.
    pub notifications: Notifications,
    /// Inbox feeds being read for this account.
    pub(crate) inbox_loads: crate::inbox::Loads,
    /// Usage and crash reporting; never transmits unless configured.
    pub telemetry: Telemetry,
    web: Option<WebAssets>,
}

impl Deref for AppState {
    type Target = Services;

    fn deref(&self) -> &Services {
        &self.services
    }
}

impl AppState {
    /// State for tests: bots answer with their stored provider (a bot
    /// without one has no account to answer), and the AI profile root is
    /// never written unless an account is used.
    pub fn new(pool: PgPool) -> Self {
        Self::with_ai(
            pool,
            Ai::new(std::env::temp_dir().join("croffle-ai-unused")),
        )
    }

    /// The same state for one handler that the engine itself calls for
    /// `device`, which then authenticates without a key; it must still be
    /// active. No route ever serves such a state.
    pub(crate) fn acting(&self, device: i64) -> Self {
        Self {
            registry: None,
            services: Services {
                base: Base {
                    device: Some(device),
                    ..self.base.clone()
                },
                ..self.services.clone()
            },
            ..self.clone()
        }
    }

    /// The node hub that routes actions and screen streams to connected
    /// nodes.
    pub fn nodes(&self) -> &Hub {
        &self.nodes
    }

    /// What the handlers of AI accounts, models and settings use of it.
    pub(crate) fn ai_state(&self) -> AiState {
        AiState {
            services: self.services.clone(),
            ai: self.ai.clone(),
            logins: self.logins.clone(),
            chats: Arc::new(self.chat.clone()),
        }
    }

    /// The event log handle whose wake-ups reach this state's subscribers.
    pub fn events(&self) -> &Events {
        &self.events
    }

    /// The AI engine that runs the vendor CLIs of the account profiles.
    pub fn ai(&self) -> &Ai {
        &self.ai
    }

    /// The installation-wide admission and reconnect gate.
    pub fn drain(&self) -> &crate::chat::Drain {
        self.chat.drain()
    }

    /// State whose AI accounts run under `ai`, for example
    /// [`Ai::from_env`], in [`ApprovalMode::Auto`]. Channels, phone
    /// notifications, and telemetry start unconfigured. There is no default
    /// browser.
    pub fn with_ai(pool: PgPool, ai: Ai) -> Self {
        Self::with_nodes(pool, ai, Hub::default())
    }

    /// [`AppState::with_ai`], reaching nodes and the default browser through
    /// `nodes`.
    pub fn with_nodes(pool: PgPool, ai: Ai, nodes: Hub) -> Self {
        let registry = Arc::new(Registry::default());
        let accounts = Accounts::new(pool.clone(), pool.clone(), &registry, None);
        let mut state = Self::workspace(pool, ai, nodes, accounts, chat::Drain::default());
        state.registry = Some(registry);
        state.register(None);
        state
    }

    pub(crate) fn workspace(
        pool: PgPool,
        ai: Ai,
        nodes: Hub,
        accounts: Accounts,
        drain: chat::Drain,
    ) -> Self {
        let mut base = Base::new(pool, accounts);
        base.drain = drain.clone();
        let nodes = nodes.with_drain(drain.clone());
        let chat = Chat::new(
            base.pool.clone(),
            base.events.clone(),
            ai.clone(),
            nodes.clone(),
        )
        .with_runtime(base.auth.clone(), drain);
        Self {
            registry: None,
            services: Services::new(base, nodes),
            chat,
            live: people::live::Live::default(),
            links: federation::link::Links::default(),
            stream_answers: true,
            ai,
            logins: ai::login::Logins::default(),
            channels: Channels::default(),
            notifications: Notifications::default(),
            inbox_loads: crate::inbox::Loads::default(),
            telemetry: Telemetry::default(),
            web: None,
        }
    }

    fn register(&self, initial: Option<&'static str>) {
        if let Some(registry) = &self.registry
            && let Ok(live) = registry.app::<Live>()
        {
            live.bind(
                registry,
                || Self {
                    registry: None,
                    web: None,
                    ..self.clone()
                },
                initial,
            );
        }
    }

    /// Open and check all workspaces, then start each active account's
    /// workers. Call once before serving; `initial` is the default AI
    /// provider from configuration for a new database.
    pub async fn start_accounts(&self, initial: &'static str) -> Result<(), Fault> {
        self.register(Some(initial));
        self.accounts.start().await
    }

    /// The same state, deciding new gated actions of bots without stored
    /// approvals by `mode` instead of the default [`ApprovalMode::Auto`].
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
    state.register(None);
    let guarded = Router::new()
        .route(
            "/api/app-versions",
            get(app_versions).fallback(method_not_allowed),
        )
        .route("/api/pair", post(api::pair).fallback(method_not_allowed))
        .route(
            "/rpc",
            get(crate::rpc::upgrade).fallback(method_not_allowed),
        )
        .route(
            "/rpc/media",
            get(viewer::upgrade).fallback(method_not_allowed),
        )
        .merge(connect::routes())
        .route_layer(middleware::from_fn(guard));
    let machines = Router::new()
        .route(
            "/node",
            get(nodes::upgrade::<AppState>).fallback(method_not_allowed),
        )
        .route(
            "/api/people/exchange",
            post(people::exchange).fallback(method_not_allowed),
        )
        .route(
            federation::EXCHANGE,
            post(federation::exchange).fallback(method_not_allowed),
        )
        .route(
            federation::link::PATH,
            get(federation::link::upgrade).fallback(method_not_allowed),
        )
        .route(
            "/hooks/{id}",
            post(channels::hook::receive).fallback(method_not_allowed),
        )
        .route_layer(middleware::from_fn(machine_guard));
    let mut app = Router::new()
        .route("/healthz", get(healthz).fallback(method_not_allowed))
        // No `HEAD`: axum would also send it to a `GET` handler, and it must
        // never use up a flow. The handlers check the origin.
        .route(
            mcp::oauth::CALLBACK_PATH,
            get(mcp::oauth::callback::<AppState>)
                .head(method_not_allowed)
                .fallback(method_not_allowed),
        )
        .route(
            mcp::oauth::CONNECTED_PATH,
            get(mcp::oauth::connected).fallback(method_not_allowed),
        )
        .route(
            mcp::oauth::FAILED_PATH,
            get(mcp::oauth::failed).fallback(method_not_allowed),
        )
        // Takes a query; the handler checks the origin.
        .route(connect::AUTHORIZE_PATH, connect::authorize())
        .merge(guarded)
        .merge(machines);
    if let Some(web) = state.web.clone() {
        for route in web::PAGE_ROUTES {
            let pages = web.clone();
            app = app.route(
                route,
                get(move |uri: Uri| std::future::ready(pages.page(&uri)))
                    .fallback(method_not_allowed),
            );
        }
        app = app.route(
            "/assets/{name}",
            get(move |uri: Uri| std::future::ready(web.asset(&uri))).fallback(method_not_allowed),
        );
    }
    app.fallback(not_found)
        .layer(middleware::from_fn(harden))
        .layer(middleware::from_fn(access_log))
        .with_state(state)
}

/// Candidate readiness without app routes, recovery, or background workers.
pub(crate) fn readiness_router(state: AppState) -> Router {
    Router::new()
        .route("/healthz", get(healthz).fallback(method_not_allowed))
        .fallback(not_found)
        .layer(middleware::from_fn(harden))
        .layer(middleware::from_fn(access_log))
        .with_state(state)
}

/// Checks shared by bootstrap, external protocols and RPC: no query, and
/// [`origin_guard`].
async fn guard(request: Request, next: Next) -> Response {
    if request.uri().query().is_some() {
        return fault(Fault::Invalid);
    }
    origin_guard(request, next).await
}

/// A browser `Origin`, when present, must equal the engine's own origin.
async fn origin_guard(request: Request, next: Next) -> Response {
    let same = request
        .extensions()
        .get::<ClientAddr>()
        .is_some_and(|client| same_origin(request.headers(), client));
    if !same {
        return fault(Fault::Forbidden);
    }
    next.run(request).await
}

/// Node links, machine exchanges and webhook deliveries: no query string and
/// no `Origin` at all. These requests never come from a web page.
async fn machine_guard(request: Request, next: Next) -> Response {
    if request.uri().query().is_some() {
        return fault(Fault::Invalid);
    }
    if request.headers().contains_key(header::ORIGIN) {
        return fault(Fault::Forbidden);
    }
    next.run(request).await
}

// Oldest supported native apps for this engine release, independent of
// the engine's own version. Public so the apps can check before pairing.
const MOBILE_MINIMUMS: &str = r#"{"ios":"0.0.0","android":"0.0.0"}"#;

async fn app_versions() -> Response {
    json(StatusCode::OK, MOBILE_MINIMUMS)
}

/// Readiness: 200 only when the database answers within
/// [`HEALTH_DB_TIMEOUT`]. The endpoint takes no input.
async fn healthz(State(state): State<AppState>, uri: Uri) -> Response {
    if uri.query().is_some() {
        return json(StatusCode::BAD_REQUEST, r#"{"error":"bad_request"}"#);
    }
    if state.drain().stopping() {
        return json(
            StatusCode::SERVICE_UNAVAILABLE,
            r#"{"status":"unavailable"}"#,
        );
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

pub(crate) async fn method_not_allowed() -> Response {
    json(
        StatusCode::METHOD_NOT_ALLOWED,
        r#"{"error":"method_not_allowed"}"#,
    )
}

async fn not_found() -> Response {
    json(StatusCode::NOT_FOUND, r#"{"error":"not_found"}"#)
}

/// Rejects oversized targets and bodies of registered routes (except the
/// `POST` exceptions bounded by [`body_limit`]), bounds handling time, and
/// adds security headers to every response. Unmatched requests reach the
/// fixed 404 fallback without reading their body.
async fn harden(request: Request, next: Next) -> Response {
    let max_uri = if request.uri().path() == connect::AUTHORIZE_PATH {
        MAX_AUTHORIZE_URI_LEN
    } else {
        MAX_URI_LEN
    };
    let mut response = if request
        .uri()
        .path_and_query()
        .is_some_and(|target| target.as_str().len() > max_uri)
    {
        json(StatusCode::URI_TOO_LONG, r#"{"error":"uri_too_long"}"#)
    } else if request.extensions().get::<MatchedPath>().is_some()
        && declares_body(&request)
        && !accepts_body(&request)
    {
        json(
            StatusCode::PAYLOAD_TOO_LARGE,
            r#"{"error":"payload_too_large"}"#,
        )
    } else {
        let limit = time_limit(&request);
        if let Ok(response) = tokio::time::timeout(limit, next.run(request)).await {
            response
        } else {
            tracing::warn!(limit_s = limit.as_secs(), "request timed out");
            timed_out()
        }
    };
    add_security_headers(&mut response);
    response
}

/// HTTP exceptions retain their protocol-specific deadlines. Paired calls
/// enforce their domain deadlines inside RPC instead.
fn time_limit(request: &Request) -> Duration {
    let path = request.uri().path();
    match (request.method(), path) {
        (&Method::GET, mcp::oauth::CALLBACK_PATH) => MCP_OAUTH_TIMEOUT,
        (&Method::POST, "/api/pair") => ACCOUNTS_TIMEOUT,
        (&Method::POST, "/api/people/exchange") => PEOPLE_TIMEOUT,
        (&Method::POST, connect::MCP_PATH) => CONNECT_TIMEOUT,
        _ => REQUEST_TIMEOUT,
    }
}

/// Whether `request` is a `POST` to a route whose declared length, if
/// any, fits its [`body_limit`]. Chunked bodies are bounded while reading.
fn accepts_body(request: &Request) -> bool {
    if request.method() != Method::POST {
        return false;
    }
    let Some(limit) = body_limit(request.uri().path()) else {
        return false;
    };
    request
        .headers()
        .get_all(header::CONTENT_LENGTH)
        .iter()
        .all(|value| {
            value
                .to_str()
                .ok()
                .filter(|length| length.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|length| length.parse::<usize>().ok())
                .is_some_and(|length| length <= limit)
        })
}

/// Largest body the `POST` route `path` takes, or `None` for a route that
/// takes no body.
fn body_limit(path: &str) -> Option<usize> {
    match path {
        "/api/pair" => Some(MAX_JSON_BYTES),
        "/api/people/exchange" => Some(MAX_PEOPLE_BYTES),
        federation::EXCHANGE => Some(federation::MAX_BYTES),
        connect::MCP_PATH => Some(MAX_CONNECT_BYTES),
        "/oauth/register" | "/oauth/token" => Some(MAX_OAUTH_BYTES),
        _ if ingress::is_hook(path) => Some(channels::webhook::MAX_BYTES),
        _ => None,
    }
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

#[cfg(test)]
mod tests {
    use axum::http::header::HeaderName;

    use super::*;

    #[test]
    fn http_exceptions_keep_their_deadlines() {
        let limit = |method: Method, path: &str| {
            let request = Request::builder()
                .method(method)
                .uri(path)
                .body(axum::body::Body::empty())
                .expect("well formed request");
            time_limit(&request)
        };
        assert_eq!(limit(Method::POST, "/api/pair"), ACCOUNTS_TIMEOUT);
        assert_eq!(limit(Method::POST, "/api/people/exchange"), PEOPLE_TIMEOUT);
        assert_eq!(limit(Method::POST, "/mcp"), CONNECT_TIMEOUT);
        assert_eq!(
            limit(Method::GET, mcp::oauth::CALLBACK_PATH),
            MCP_OAUTH_TIMEOUT
        );
        assert_eq!(limit(Method::POST, "/rpc"), REQUEST_TIMEOUT);
        assert_eq!(
            limit(Method::POST, mcp::oauth::CALLBACK_PATH),
            REQUEST_TIMEOUT
        );
    }

    #[test]
    fn only_remaining_http_exceptions_accept_bounded_bodies() {
        let req = |method: Method, uri: &str, length: Option<&str>| {
            let mut builder = Request::builder().method(method).uri(uri);
            if let Some(length) = length {
                builder = builder.header(header::CONTENT_LENGTH, length);
            }
            builder
                .body(axum::body::Body::empty())
                .expect("well formed request")
        };
        for (path, limit) in [
            ("/api/pair", MAX_JSON_BYTES),
            ("/api/people/exchange", MAX_PEOPLE_BYTES),
            (federation::EXCHANGE, federation::MAX_BYTES),
            ("/mcp", MAX_CONNECT_BYTES),
            ("/oauth/register", MAX_OAUTH_BYTES),
            ("/oauth/token", MAX_OAUTH_BYTES),
            (
                "/hooks/0123456789abcdef0123456789abcdef",
                channels::webhook::MAX_BYTES,
            ),
        ] {
            assert!(accepts_body(&req(Method::POST, path, None)), "{path}");
            assert!(
                accepts_body(&req(Method::POST, path, Some(&limit.to_string()))),
                "{path}"
            );
            assert!(
                !accepts_body(&req(Method::POST, path, Some(&(limit + 1).to_string()))),
                "{path}"
            );
            assert!(!accepts_body(&req(Method::GET, path, Some("1"))), "{path}");
            assert!(
                !accepts_body(&req(Method::POST, &format!("{path}/"), Some("1"))),
                "{path}"
            );
        }
        for invalid in ["1025", "+1", "-1", "", " 1", "1,1"] {
            assert!(!accepts_body(&req(
                Method::POST,
                "/api/pair",
                Some(invalid)
            )));
        }
        for path in [
            "/api/accounts",
            "/api/bots",
            "/api/bots/import",
            "/api/nodes/pair",
            "/api/nodes/12/scopes",
            "/api/devices/3/revoke",
            "/api/chat/read",
            "/api/chat/files",
            "/api/chat/images",
            "/api/vault",
            "/api/connect",
            "/api/connect/consent",
            "/api/mcp/oauth/callback",
            "/api/usage",
            "/api/bot-waits",
            "/ws",
            "/rpc",
            "/rpc/media",
            "/node",
            "/healthz",
            "/hooks/0123456789abcdef",
            "/",
        ] {
            assert!(!accepts_body(&req(Method::POST, path, Some("1"))), "{path}");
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
