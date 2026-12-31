//! HTTP bootstrap, external protocols, static documents and RPC upgrades.
//!
//! Paired app operations use `/rpc`; interactive media uses `/rpc/media`.
//! HTTP remains only for readiness, pairing and version bootstrap, peer
//! exchanges, external OAuth/MCP/webhooks and the web application's documents.
//! Every response receives restrictive security headers. Browser-facing
//! entry points enforce same-origin requests; machine entry points refuse
//! browser origins. Request limits use only the admitted client address,
//! never untrusted forwarding headers.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::db::PgPool;
use axum::Router;
use axum::extract::{MatchedPath, Request, State};
use axum::http::header::{self, HeaderMap, HeaderName, HeaderValue};
use axum::http::{Method, StatusCode, Uri};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use croffle_proto::MAX_CHAT_TEXT_BYTES;

use crate::accounts::{Accounts, Registry};
use crate::ai::{self, Ai};
use crate::auth::Auth;
use crate::channels::{self, Channels};
use crate::chat::Chat;
use crate::config::ApprovalMode;
use crate::events::Events;
use crate::ingress::{self, ClientAddr};
use crate::nodes::Hub;
use crate::notifications::Notifications;
use crate::telemetry::Telemetry;
use crate::web::{self, WebAssets};
use crate::{
    Fault, api, chat, connect, db, federation, integrations, mcp, nodes, people, vault, viewer,
};

/// Longest accepted request target (path plus query), in bytes.
pub const MAX_URI_LEN: usize = 2048;
/// Default domain input limit and pairing HTTP body limit, in bytes.
pub const MAX_JSON_BYTES: usize = 1024;
/// Largest Documents domain input, in bytes.
pub const MAX_DOCUMENT_BYTES: usize = 128 * 1024;
/// BotProfile: even fully escaped, a 64 KiB SOUL and a
/// base64-encoded 32 KiB photo fit alongside the name, bio and envelope.
pub const MAX_BOT_PROFILE_BYTES: usize = 648 * 1024;
/// Largest BotImport domain input with chats or notes, in bytes.
pub const MAX_BOT_IMPORT_BYTES: usize = 32 * 1024 * 1024;
/// Imports of only personality, memory and skills retain their smaller bound.
pub(crate) const MAX_BOT_PROFILE_IMPORT_BYTES: usize = 1024 * 1024;
/// The selected folder and optional file path of a node preview.
pub(crate) const MAX_NODE_IMPORT_BYTES: usize = 8 * 1024;
/// Largest AiSettingsSet domain input, in bytes:
/// a bot's largest AI order ([`MAX_STEPS`](crate::settings::MAX_STEPS)
/// steps of the longest provider, account IDs, models, and efforts, all in
/// Fast mode) fits.
pub const MAX_AI_SETTINGS_BYTES: usize = 128 * 1024;
/// Largest AiDreamsChange or Skills domain input, including an
/// escaped skill draft.
pub const MAX_IDEA_BYTES: usize = 64 * 1024;
/// Largest SchedulesChange domain input, in bytes: a schedule's text of 2048
/// bytes, however it is escaped, and 1 KiB for the rest.
pub const MAX_SCHEDULE_BYTES: usize = 6 * 2048 + 1024;
/// Largest ChatTreeChange domain input, in bytes:
/// a group chat of the most members with the longest IDs and title fits.
pub const MAX_TREE_BYTES: usize = 4 * 1024;
/// Largest NodeSetScopes domain input, including two lists of up to
/// 128 bot IDs each (the proposed grant and the one the device reviewed).
pub const MAX_NODE_GRANT_BYTES: usize = 8 * 1024;
/// Largest accepted notification registration body in bytes, for either
/// a gateway send token or a Web Push subscription.
pub const MAX_NOTIFICATIONS_BYTES: usize = 8 * 1024;
/// Largest McpChange domain input, in bytes: an
/// added server with the longest name and URL, even fully escaped, and the
/// most bots of the longest IDs fits.
pub const MAX_MCP_BYTES: usize = 16 * 1024;
/// Largest MCP OAuth domain input, in bytes: a start with a long client ID and
/// scope fits, and so does a query as long as the redirect target takes
/// ([`MAX_URI_LEN`]).
pub const MAX_MCP_OAUTH_BYTES: usize = 4 * 1024;
/// Largest IntegrationsChange domain input, in
/// bytes: the longest label, even fully escaped, with the most bots of the
/// longest IDs fits.
pub const MAX_INTEGRATIONS_BYTES: usize = 8 * 1024;
/// Largest ChannelsChange domain input, in bytes:
/// the largest stored configuration fits twice.
pub const MAX_CHANNELS_BYTES: usize = 128 * 1024;
/// A shared room request, including an owner's fully escaped reply and rule.
pub const MAX_PEOPLE_BYTES: usize = 64 * 1024;
/// A profile update with an encoded avatar.
pub const MAX_ACCOUNTS_BYTES: usize = 128 * 1024;
/// A sharing update with escaped rules for every one of 64 bots.
pub const MAX_SOCIAL_BYTES: usize = 544 * 1024;
/// Largest Manage domain input, in bytes: two
/// of the longest secrets a channel takes, even fully escaped, fit.
pub const MAX_MANAGE_BYTES: usize = 64 * 1024;
/// Largest external MCP body and ConnectedApps domain input, in bytes:
/// the longest chat text, even fully escaped, fits.
pub const MAX_CONNECT_BYTES: usize = 128 * 1024;
const _: () = assert!(MAX_CONNECT_BYTES > 6 * MAX_CHAT_TEXT_BYTES + 1024);
/// Largest accepted request body of `POST /oauth/register` and `POST
/// /oauth/token`, in bytes.
pub const MAX_OAUTH_BYTES: usize = 8 * 1024;
/// Longest accepted request target of `GET /oauth/authorize`, in bytes: an
/// app's opaque `state` can be long.
pub const MAX_AUTHORIZE_URI_LEN: usize = 8 * 1024;
/// Upper bound for handling one request.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// Accepting a member invitation can create and migrate a PostgreSQL database.
pub const ACCOUNTS_TIMEOUT: Duration = Duration::from_secs(60);
/// Receive the reviewed history, check pictures and commit the import.
pub(crate) const BOT_IMPORT_TIMEOUT: Duration = Duration::from_secs(120);
/// A node preview can transfer a database in chunks over the node link.
pub(crate) const NODE_IMPORT_TIMEOUT: Duration = Duration::from_secs(180);
/// Upper bound for MCP OAuth operations and the redirect target, which
/// contact an MCP server's authorization server.
pub const MCP_OAUTH_TIMEOUT: Duration = Duration::from_secs(60);
/// Upper bound for IntegrationsChange, which contacts an integration
/// provider.
pub const INTEGRATIONS_TIMEOUT: Duration = Duration::from_secs(60);
/// Upper bound for ChannelsChange, which checks new secrets with the
/// chat platform.
pub const CHANNELS_TIMEOUT: Duration = Duration::from_secs(60);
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
/// Upper bound for VaultRequestsChange: finding a login takes up to
/// two password manager lookups of 15 seconds, one after the other, besides
/// its own work.
pub const SECRET_REQUESTS_TIMEOUT: Duration =
    Duration::from_secs(30).saturating_add(REQUEST_TIMEOUT);
/// Upper bound for VaultChange: listing the items of a vault takes a
/// password manager up to 60 seconds, and a node may add its share, besides
/// the request's own work.
pub const VAULT_TIMEOUT: Duration = Duration::from_secs(60)
    .saturating_add(vault::providers::LINK)
    .saturating_add(REQUEST_TIMEOUT);
/// Upper bound for ImageUpload: the largest picture arrives in
/// time at 1 Mbit/s.
pub const IMAGE_TIMEOUT: Duration = Duration::from_secs(60);
/// Upper bound for a credited file upload: the largest body arrives in time
/// at 1 Mbit/s.
pub const FILE_TIMEOUT: Duration = Duration::from_secs(180);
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

/// Shared state of the HTTP and RPC entry points.
#[derive(Clone)]
pub struct AppState {
    // Only the entry state keeps the registry alive, never the states
    // registered in it or held by its workers.
    registry: Option<Arc<Registry>>,
    /// Set only by [`AppState::acting`].
    pub(crate) device: Option<i64>,
    pub(crate) accounts: Accounts,
    pub(crate) pool: PgPool,
    pub(crate) auth: Auth,
    pub(crate) events: Events,
    /// Workspace-local resource invalidations shared by all app sessions.
    pub(crate) changes: crate::rpc::changes::Changes,
    /// What rooms show without storing it, shared by all accounts.
    pub live: people::live::Live,
    /// Whether a room sees the reply of a bot grow. Else it only sees that the
    /// bot answers.
    pub stream_answers: bool,
    /// Links to other servers and from them, used by the listener's state.
    pub(crate) links: federation::link::Links,
    pub(crate) chat: Chat,
    pub(crate) nodes: Hub,
    /// Runs the vendor CLIs of the AI account profiles.
    pub(crate) ai: Ai,
    /// In-progress AI account logins, held in memory only.
    pub(crate) logins: ai::login::Logins,
    /// Linked chat channels; none unless configured.
    pub channels: Channels,
    /// Optional Apple and Web Push notifications; unconfigured by default.
    pub notifications: Notifications,
    /// Usage and crash reporting; never transmits unless configured.
    pub telemetry: Telemetry,
    /// In-progress MCP OAuth flows, held in memory only.
    pub(crate) oauth: mcp::oauth::Flows,
    /// In-progress integration sign-ins, held in memory only.
    pub(crate) integrations: integrations::api::Flows,
    web: Option<WebAssets>,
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
            device: Some(device),
            ..self.clone()
        }
    }

    /// The node hub that routes actions and screen streams to connected
    /// nodes.
    pub fn nodes(&self) -> &Hub {
        &self.nodes
    }

    /// The event log handle whose wake-ups reach this state's subscribers.
    pub fn events(&self) -> &Events {
        &self.events
    }

    /// The AI engine that runs the vendor CLIs of the account profiles.
    pub fn ai(&self) -> &Ai {
        &self.ai
    }

    /// The chat's drain gate, closed by a development reload.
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
        let changes = crate::rpc::changes::Changes::default();
        let events = Events::with_changes(pool.clone(), changes.clone());
        let auth = Auth::for_account(pool.clone(), accounts.clone());
        let chat = Chat::new(pool.clone(), events.clone(), ai.clone(), nodes.clone())
            .with_runtime(auth.clone(), drain);
        Self {
            registry: None,
            device: None,
            accounts,
            auth,
            chat,
            events,
            changes,
            live: people::live::Live::default(),
            links: federation::link::Links::default(),
            stream_answers: false,
            nodes,
            ai,
            logins: ai::login::Logins::default(),
            channels: Channels::default(),
            notifications: Notifications::default(),
            telemetry: Telemetry::default(),
            oauth: mcp::oauth::Flows::default(),
            integrations: integrations::api::Flows::default(),
            web: None,
            pool,
        }
    }

    fn register(&self, initial: Option<&'static str>) {
        if let Some(registry) = &self.registry {
            registry.bind(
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
        .route("/node", get(nodes::upgrade).fallback(method_not_allowed))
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
            post(channels::webhook::receive).fallback(method_not_allowed),
        )
        .route_layer(middleware::from_fn(machine_guard));
    let mut app = Router::new()
        .route("/healthz", get(healthz).fallback(method_not_allowed))
        // No `HEAD`: axum would also send it to a `GET` handler, and it must
        // never use up a flow. The handlers check the origin.
        .route(
            mcp::oauth::CALLBACK_PATH,
            get(mcp::oauth::callback)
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

/// Only the admitted client address can qualify for plain HTTP, never
/// the Host. Require a valid Host even when the client omits Origin.
pub(crate) fn vault_transport(headers: &HeaderMap, client: &ClientAddr) -> bool {
    (client.https() || client.is_local()) && requested(headers, client).is_some()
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
    let Ok(origin) = origin.to_str() else {
        return false;
    };
    let (Ok(claimed), Some(own)) = (url::Url::parse(origin), requested(headers, client)) else {
        return false;
    };
    // Browsers send the canonical serialization; anything else (a path,
    // credentials, upper case, an explicit default port) is not an origin.
    let claimed = claimed.origin();
    claimed.is_tuple() && claimed.ascii_serialization() == origin && claimed == own.origin()
}

/// The URL of the origin a request was sent to, with the path `/`: the
/// scheme the client used and the single `Host` authority, normalized.
/// `None` for a missing, repeated, or malformed `Host`.
fn requested(headers: &HeaderMap, client: &ClientAddr) -> Option<url::Url> {
    let mut hosts = headers.get_all(header::HOST).iter();
    let (Some(host), None) = (hosts.next(), hosts.next()) else {
        return None;
    };
    let host = host.to_str().ok()?;
    if host.is_empty() || host.contains(['/', '\\', '@', '?', '#']) {
        return None;
    }
    let scheme = if client.https() { "https" } else { "http" };
    url::Url::parse(&format!("{scheme}://{host}")).ok()
}

/// [`requested`] when OAuth or a room invitation may use it: HTTPS, or plain HTTP to
/// `localhost` or a loopback address.
pub(crate) fn own_origin(headers: &HeaderMap, client: &ClientAddr) -> Option<url::Url> {
    let url = requested(headers, client)?;
    (client.https() || loopback_origin(&url)).then_some(url)
}

pub(crate) fn loopback_origin(url: &url::Url) -> bool {
    match url.host() {
        Some(url::Host::Domain(name)) => name == "localhost",
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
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

/// Responds with the JSON body `{"error":"<code>"}` and the status that
/// matches `fault`.
pub(crate) fn fault(fault: Fault) -> Response {
    match fault {
        Fault::Invalid => json(StatusCode::BAD_REQUEST, r#"{"error":"invalid"}"#),
        Fault::Unauthorized => json(StatusCode::UNAUTHORIZED, r#"{"error":"unauthorized"}"#),
        Fault::Forbidden => json(StatusCode::FORBIDDEN, r#"{"error":"forbidden"}"#),
        Fault::Limited => json(StatusCode::TOO_MANY_REQUESTS, r#"{"error":"limited"}"#),
        Fault::Runaway => json(StatusCode::TOO_MANY_REQUESTS, r#"{"error":"runaway"}"#),
        Fault::Conflict => json(StatusCode::CONFLICT, r#"{"error":"conflict"}"#),
        Fault::Unavailable => json(
            StatusCode::SERVICE_UNAVAILABLE,
            r#"{"error":"unavailable"}"#,
        ),
    }
}

/// The answer to a request that took too long.
pub(crate) fn timed_out() -> Response {
    json(StatusCode::SERVICE_UNAVAILABLE, r#"{"error":"timeout"}"#)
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
        forwarded_client("127.0.0.1", https)
    }

    fn forwarded_client(ip: &str, https: bool) -> ClientAddr {
        let key = "ab".repeat(32);
        let policy = crate::ingress::IngressPolicy::from_lookup(|name| match name {
            crate::ingress::PROXY_KEY => Some(key.clone().into()),
            crate::ingress::ALLOW_PUBLIC => Some("1".into()),
            _ => None,
        })
        .expect("valid proxy key");
        let mut headers = HeaderMap::new();
        for (name, value) in [
            (crate::ingress::PROXY_KEY_HEADER, key.as_str()),
            (crate::ingress::FORWARDED_FOR_HEADER, ip),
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
    fn vault_http_uses_the_admitted_client_not_the_host_or_proxy_peer() {
        let mut headers = HeaderMap::new();
        let lan = crate::ingress::IngressPolicy::default()
            .admit(
                [192, 168, 1, 2].into(),
                &Method::POST,
                &Uri::from_static("/api/vault"),
                &mut headers,
            )
            .expect("admitted client");
        headers.insert(header::HOST, HeaderValue::from_static("engine.example.com"));
        assert!(vault_transport(&headers, &lan));
        assert!(vault_transport(&headers, &client(false)));
        for ip in ["::ffff:192.168.1.2", "169.254.1.2", "fd00::2", "fe80::2"] {
            assert!(vault_transport(&headers, &forwarded_client(ip, false)));
        }
        let public = forwarded_client("203.0.113.2", false);
        let secure = forwarded_client("203.0.113.2", true);
        assert!(!vault_transport(&headers, &public));
        assert!(vault_transport(&headers, &secure));
        headers.insert(header::HOST, HeaderValue::from_static("localhost:8080"));
        assert!(!vault_transport(&headers, &public));
    }

    #[test]
    fn vault_requires_one_valid_host_even_without_origin() {
        for client in [client(false), client(true)] {
            let mut headers = HeaderMap::new();
            assert!(!vault_transport(&headers, &client));
            headers.insert(header::HOST, HeaderValue::from_static("bad/host"));
            assert!(!vault_transport(&headers, &client));
            headers.insert(header::HOST, HeaderValue::from_static("localhost"));
            headers.append(header::HOST, HeaderValue::from_static("localhost"));
            assert!(!vault_transport(&headers, &client));
        }
    }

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
