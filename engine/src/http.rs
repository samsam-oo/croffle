//! HTTP routes and request hardening.
//!
//! Routes: `/healthz` (readiness), `GET /api/app-versions` (mobile minimums),
//! `POST /api/pair`, `GET`/`POST /api/bots`, `POST /api/bots/import`,
//! `POST /api/bots/delete`,
//! `GET`/`POST /api/accounts` and `GET`/`POST /api/social`,
//! `GET`/`POST /api/federation` and machine-only `POST /api/federation/exchange`,
//! `POST /api/nodes/pair` and `GET`/`POST /api/nodes/linked` (see
//! [`crate::api`]), `GET`/`POST /api/people`, `GET /api/people/pending` and
//! machine-only `POST /api/people/exchange` (see [`crate::people`]),
//! `GET /api/nodes` and
//! `POST /api/nodes/{id}/scopes`, `POST /api/nodes/{id}/bot-import`
//! and `POST /api/nodes/{id}/name` (see
//! [`crate::nodes`]), `GET /ws` (see [`crate::socket`]) and `GET /rpc`
//! (see [`crate::rpc`]),
//! `GET /api/nodes/{id}/screen` (see [`crate::viewer`]),
//! `GET /api/browser/{bot}` and `GET /api/nodes/{id}/browser/{bot}` (see
//! [`crate::browser`]),
//! `GET /api/sessions/{id}/screenshots` (see `screenshots.rs`),
//! `POST /api/chat/images` and `GET /api/chat/images/{cursor}/{index}` (see
//! `images.rs`), `POST /api/chat/files`, `GET /api/chat/files/{cursor}` and
//! `GET /api/chat/files/{cursor}/{index}` (see `files.rs`),
//! `GET /api/devices`
//! and `POST /api/devices/{id}/revoke`, `POST /api/chat/history` (see
//! [`crate::api`]), `GET`/`POST /api/chat/tree` (see `chat/tree.rs`),
//! `POST /api/chat/context`, `POST /api/chat/compact` and
//! `POST /api/chat/context/settings` (see `ai/compact/api.rs`),
//! `POST /api/chat/read` (see `chat/read.rs`),
//! `POST /api/chat/search` (see `chat/search.rs`),
//! `POST /api/chat/archived` (see `chat/archived.rs`),
//! `GET`/`POST /api/chat/hidden` (see `chat/hidden.rs`),
//! `GET`/`POST /api/chat/auto-organize` (see `chat/auto_organize.rs`),
//! `POST /api/chat/quotes` (see `chat/quote.rs`), `POST /api/chat/rewind` and
//! `POST /api/chat/rewind/undo` (see `chat/rewind.rs`), `POST /api/chat/fork`
//! (see `chat/fork.rs`),
//! `GET`/`POST /api/telemetry` and `POST /api/telemetry/report` (see
//! [`crate::telemetry`]), `GET`/`POST /api/notifications`, `/api/notifications/web`,
//! `/api/notifications/security`,
//! `GET /api/notifications/binding` and `POST /api/notifications/preview`
//! (see [`crate::notifications`]), `GET`/`POST /api/inbox` and
//! `/api/inbox/alerts`, `GET /api/usage` (see `usage/api.rs`), `GET /api/ai`,
//! `POST /api/ai/accounts`, `POST /api/ai/rename`, `POST /api/ai/settings`,
//! `GET`/`POST /api/ai/helper`, `GET`/`POST /api/ai/images`,
//! `GET`/`POST /api/ai/approvals`, `GET`/`POST /api/ai/learning`,
//! `GET`/`POST /api/ai/dreams`, `GET`/`POST /api/ai/permissions`, and
//! `POST /api/ai/remove` (see [`crate::ai::data`]), `POST /api/ai/models`
//! (see [`crate::ai::catalog`]), `POST /api/ai/login`
//! (see [`crate::ai::login`]), `POST /api/ai/cancel` (see
//! [`crate::chat`]), `GET /api/jobs`, `GET /api/jobs/{id}` and
//! `POST /api/jobs/{id}/stop` (see [`chat::job::api`]),
//! `GET /api/bot-waits` and `GET /api/bot-waits/{job_id}/reply` (see `chat/waits.rs`),
//! `GET`/`POST /api/schedules` (see [`ai::tools::schedule`]),
//! `POST /api/skills` (see `ai/tools/skill/device.rs`),
//! `POST /api/manage` (see `ai/tools/manage.rs`),
//! `POST /api/documents` and `POST /api/bots/profile` (see [`crate::documents`]),
//! `GET`/`POST /api/mcp`
//! (see `mcp.rs`), `GET`/`POST /api/mcp/oauth` and its redirect target
//! `GET /api/mcp/oauth/callback` with the fixed pages
//! `GET /mcp/oauth/connected` and `GET /mcp/oauth/failed`, and
//! `POST /api/mcp/oauth/callback` for the native app (see
//! `mcp/oauth.rs`), `GET /api/mcp/nodes/{id}` (see `nodes/mcp.rs`),
//! `GET`/`POST /api/integrations` (see
//! `integrations/api.rs`), `GET`/`POST /api/vault` and `/api/vault/requests`
//! (both require HTTPS for public clients; see `vault.rs`),
//! `GET`/`POST /api/asking` (see
//! `ai/tools/asking.rs`), `GET`/`POST /api/ai/asking` (see
//! `ai/tools/asking/preferences.rs`), `GET`/`POST /api/channels` (see
//! `channels/api.rs`), webhook deliveries on `POST /hooks/{id}` (see
//! `channels/webhook.rs`), the MCP endpoint for outside apps `POST /mcp`
//! with its `/.well-known/oauth-*` metadata, `POST /oauth/register`,
//! `GET /oauth/authorize`, `POST /oauth/token`, `POST /api/connect`, and
//! `POST /api/connect/consent` (see `connect.rs`), the node link
//! `GET /node` (see [`crate::nodes`]), and, when the web UI is loaded, `GET /`,
//! the app's page addresses under `/chats` and `/settings`, and
//! `GET /assets/{name}` (see [`crate::web`]). Every HTTP response
//! carries restrictive security headers and no CORS headers, so browsers
//! keep the default same-origin policy; only the UI responses set their own
//! `Cache-Control` and content security policy. Only the JSON `POST` routes,
//! webhook deliveries (bounded by `channels::webhook::MAX_BYTES`), the
//! form of `/oauth/token`, and the picture of `POST /api/chat/images`
//! (bounded by `images::MAX_BYTES`) included, accept a request body, bounded by
//! [`MAX_JSON_BYTES`] except for `/api/documents`, bounded by [`MAX_DOCUMENT_BYTES`],
//! `/api/chat/files`, bounded by `files::MAX_BODY`,
//! `/api/bots/profile`, bounded by [`MAX_BOT_PROFILE_BYTES`],
//! `/api/bots/import`, bounded by [`MAX_BOT_IMPORT_BYTES`],
//! `/api/manage`, bounded by [`MAX_MANAGE_BYTES`],
//! `/api/ai/settings`, bounded by [`MAX_AI_SETTINGS_BYTES`],
//! `/api/ai/dreams` and `/api/skills`, bounded by [`MAX_IDEA_BYTES`],
//! `/api/schedules`, bounded by [`MAX_SCHEDULE_BYTES`],
//! `/api/nodes/{id}/scopes`, bounded by [`MAX_NODE_GRANT_BYTES`],
//! `/api/nodes/{id}/bot-import`, bounded by [`MAX_NODE_IMPORT_BYTES`],
//! `/api/chat/tree`, bounded by [`MAX_TREE_BYTES`], `/api/chat/archived`,
//! bounded by `chat::archived::MAX_BYTES`, `/api/notifications`
//! and `/api/notifications/web`,
//! bounded by [`MAX_NOTIFICATIONS_BYTES`], `/api/inbox`, bounded by
//! `inbox::MAX_BYTES`, `/api/mcp`, bounded by
//! [`MAX_MCP_BYTES`], `/api/mcp/oauth` and its callback, bounded by
//! [`MAX_MCP_OAUTH_BYTES`], `/api/integrations`, bounded by
//! [`MAX_INTEGRATIONS_BYTES`], `/api/vault` and `/api/vault/requests`, bounded
//! by `vault::MAX_BYTES`, `/api/asking`, bounded by
//! `ai::tools::asking::MAX_BYTES`, `/api/channels`, bounded by
//! [`MAX_CHANNELS_BYTES`], `/api/people` and `/api/people/exchange`, bounded
//! by [`MAX_PEOPLE_BYTES`], `/api/federation` and `/api/federation/exchange`,
//! bounded by `federation::settings::MAX_BYTES` and `federation::MAX_BYTES`,
//! `/api/accounts` and `/api/social`, bounded by
//! [`MAX_ACCOUNTS_BYTES`] and [`MAX_SOCIAL_BYTES`], `/mcp` and `/api/connect`, bounded by
//! [`MAX_CONNECT_BYTES`], and `/oauth/register` and `/oauth/token`, bounded
//! by [`MAX_OAUTH_BYTES`]. Routes take no query string (credentials never
//! travel in URLs), except `GET /api/usage`, whose query names a time zone, a
//! period, and lists, `GET /api/jobs`, whose query names a chat,
//! `GET /api/bot-waits`, whose query selects a sender chat and page,
//! `GET /api/bot-waits/{job_id}/reply`, whose query selects a sender chat and
//! reply byte offset, and two that OAuth requires. No query is ever logged.
//! The two of OAuth are the redirect target, whose one-time `state` and
//! authorization code arrive in its query, and `/oauth/authorize`, whose
//! query holds an outside app's sign-in request. A page of the web UI takes
//! none either, except the bots of a new chat (see [`crate::web`]), and
//! redirects to its address without anything else in the query. The API,
//! OAuth, MCP, and socket routes and the redirect target refuse browser
//! requests whose `Origin` is not the engine's own; the node link, room
//! and federation exchanges and webhook deliveries refuse every request that carries an
//! `Origin`, since none comes from a browser. Handling is bounded by
//! [`REQUEST_TIMEOUT`], except for the OAuth start and redirect target,
//! which wait for an authorization server, bounded by
//! [`MCP_OAUTH_TIMEOUT`], `POST /api/integrations`, which waits for an
//! integration provider, bounded by [`INTEGRATIONS_TIMEOUT`],
//! `POST /api/channels`, which waits for a chat platform, bounded by
//! [`CHANNELS_TIMEOUT`], `POST /api/pair`, which can provision a
//! workspace, bounded by [`ACCOUNTS_TIMEOUT`], the two import routes,
//! bounded by [`BOT_IMPORT_TIMEOUT`] and [`NODE_IMPORT_TIMEOUT`],
//! `POST /api/people`, which can wait for AI and the
//! room host, bounded by [`PEOPLE_TIMEOUT`], `POST /api/chat/tree`, whose Organize waits for
//! the helper AI, bounded by [`TREE_TIMEOUT`], `POST /api/manage`, which may
//! run any of these, bounded by [`MANAGE_TIMEOUT`], `POST /mcp`, bounded
//! by [`CONNECT_TIMEOUT`], `POST /api/vault/requests`, which can wait for
//! password managers, bounded by [`SECRET_REQUESTS_TIMEOUT`],
//! `POST /api/vault`, which can wait for a password manager to list a whole
//! vault, bounded by [`VAULT_TIMEOUT`], and
//! `POST /api/chat/images` and `POST /api/chat/files`, whose upload can take
//! long on a slow network, bounded by [`IMAGE_TIMEOUT`] and [`FILE_TIMEOUT`].
//! A request over its bound is answered `503` and logged as one warning with
//! the bound alone.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::db::PgPool;
use axum::Router;
use axum::extract::{MatchedPath, Request, State};
use axum::handler::Handler;
use axum::http::header::{self, HeaderMap, HeaderName, HeaderValue};
use axum::http::{Method, StatusCode, Uri};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use croffle_proto::MAX_CHAT_TEXT_BYTES;
use futures_util::future::BoxFuture;

use crate::accounts::{self, Accounts, Registry};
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
    Fault, api, browser, chat, connect, db, documents, federation, files, images, inbox,
    integrations, mcp, nodes, notifications, people, screenshots, socket, telemetry, usage, vault,
    viewer,
};

/// Longest accepted request target (path plus query), in bytes.
pub const MAX_URI_LEN: usize = 2048;
/// Largest accepted JSON request body, in bytes.
pub const MAX_JSON_BYTES: usize = 1024;
/// Largest JSON body of `POST /api/documents`, in bytes.
pub const MAX_DOCUMENT_BYTES: usize = 128 * 1024;
/// `POST /api/bots/profile`: even fully escaped, a 64 KiB SOUL and a
/// base64-encoded 32 KiB photo fit alongside the name, bio and envelope.
pub const MAX_BOT_PROFILE_BYTES: usize = 648 * 1024;
/// Largest JSON body of `POST /api/bots/import` with chats or notes, in bytes.
pub const MAX_BOT_IMPORT_BYTES: usize = 32 * 1024 * 1024;
/// Imports of only personality, memory and skills retain their smaller bound.
pub(crate) const MAX_BOT_PROFILE_IMPORT_BYTES: usize = 1024 * 1024;
/// The selected folder and optional file path of a node preview.
pub(crate) const MAX_NODE_IMPORT_BYTES: usize = 8 * 1024;
/// Largest accepted JSON request body of `POST /api/ai/settings`, in bytes:
/// a bot's largest AI order ([`MAX_STEPS`](crate::settings::MAX_STEPS)
/// steps of the longest provider, account IDs, models, and efforts, all in
/// Fast mode) fits.
pub const MAX_AI_SETTINGS_BYTES: usize = 128 * 1024;
/// Largest `POST /api/ai/dreams` or `POST /api/skills` body, including an
/// escaped skill draft.
pub const MAX_IDEA_BYTES: usize = 64 * 1024;
/// Largest JSON body of `/api/schedules`, in bytes: a schedule's text of 2048
/// bytes, however it is escaped, and 1 KiB for the rest.
pub const MAX_SCHEDULE_BYTES: usize = 6 * 2048 + 1024;
/// Largest accepted JSON request body of `POST /api/chat/tree`, in bytes:
/// a group chat of the most members with the longest IDs and title fits.
pub const MAX_TREE_BYTES: usize = 4 * 1024;
/// Largest `POST /api/nodes/{id}/scopes` body, including two lists of up to
/// 128 bot IDs each (the proposed grant and the one the device reviewed).
pub const MAX_NODE_GRANT_BYTES: usize = 8 * 1024;
/// Largest accepted notification registration body in bytes, for either
/// a gateway send token or a Web Push subscription.
pub const MAX_NOTIFICATIONS_BYTES: usize = 8 * 1024;
/// Largest accepted JSON request body of `POST /api/mcp`, in bytes: an
/// added server with the longest name and URL, even fully escaped, and the
/// most bots of the longest IDs fits.
pub const MAX_MCP_BYTES: usize = 16 * 1024;
/// Largest accepted JSON request body of `POST /api/mcp/oauth` and `POST
/// /api/mcp/oauth/callback`, in bytes: a start with a long client ID and
/// scope fits, and so does a query as long as the redirect target takes
/// ([`MAX_URI_LEN`]).
pub const MAX_MCP_OAUTH_BYTES: usize = 4 * 1024;
/// Largest accepted JSON request body of `POST /api/integrations`, in
/// bytes: the longest label, even fully escaped, with the most bots of the
/// longest IDs fits.
pub const MAX_INTEGRATIONS_BYTES: usize = 8 * 1024;
/// Largest accepted JSON request body of `POST /api/channels`, in bytes:
/// the largest stored configuration fits twice.
pub const MAX_CHANNELS_BYTES: usize = 128 * 1024;
/// A shared room request, including an owner's fully escaped reply and rule.
pub const MAX_PEOPLE_BYTES: usize = 64 * 1024;
/// A profile update with an encoded avatar.
pub const MAX_ACCOUNTS_BYTES: usize = 128 * 1024;
/// A sharing update with escaped rules for every one of 64 bots.
pub const MAX_SOCIAL_BYTES: usize = 544 * 1024;
/// Largest accepted JSON request body of `POST /api/manage`, in bytes: two
/// of the longest secrets a channel takes, even fully escaped, fit.
pub const MAX_MANAGE_BYTES: usize = 64 * 1024;
/// Largest accepted JSON request body of `POST /mcp` and `POST
/// /api/connect`, in bytes: the longest chat text, even fully escaped, fits.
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
const BOT_IMPORT_TIMEOUT: Duration = Duration::from_secs(120);
/// A node preview can transfer a database in chunks over the node link.
const NODE_IMPORT_TIMEOUT: Duration = Duration::from_secs(180);
/// Upper bound for `POST /api/mcp/oauth` and its redirect target, which
/// contact an MCP server's authorization server.
pub const MCP_OAUTH_TIMEOUT: Duration = Duration::from_secs(60);
/// Upper bound for `POST /api/integrations`, which contacts an integration
/// provider.
pub const INTEGRATIONS_TIMEOUT: Duration = Duration::from_secs(60);
/// Upper bound for `POST /api/channels`, which checks new secrets with the
/// chat platform.
pub const CHANNELS_TIMEOUT: Duration = Duration::from_secs(60);
/// One shared room AI call plus database and host requests.
pub const PEOPLE_TIMEOUT: Duration = people::AI_TIMEOUT.saturating_add(Duration::from_secs(30));
/// Upper bound for `POST /api/chat/tree`: Organize waits for one helper run
/// ([`Ai::assist`]) besides its own work.
pub const TREE_TIMEOUT: Duration = ai::assist::DEADLINE.saturating_add(REQUEST_TIMEOUT);
/// Upper bound for `POST /api/chat/rewind`, which waits for a running reply to
/// stop, and `POST /api/chat/fork`, which may copy a long chat.
pub const BRANCH_TIMEOUT: Duration = chat::rewind::STOP_WAIT.saturating_add(REQUEST_TIMEOUT);
/// Upper bound for `POST /api/manage`, which runs one approved request
/// within its own route's bound, at most [`TREE_TIMEOUT`], besides its own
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
/// Upper bound for `POST /api/vault/requests`: finding a login takes up to
/// two password manager lookups of 15 seconds, one after the other, besides
/// its own work.
pub const SECRET_REQUESTS_TIMEOUT: Duration =
    Duration::from_secs(30).saturating_add(REQUEST_TIMEOUT);
/// Upper bound for `POST /api/vault`: listing the items of a vault takes a
/// password manager up to 60 seconds, and a node may add its share, besides
/// the request's own work.
pub const VAULT_TIMEOUT: Duration = Duration::from_secs(60)
    .saturating_add(vault::providers::LINK)
    .saturating_add(REQUEST_TIMEOUT);
/// Upper bound for `POST /api/chat/images`: the largest picture arrives in
/// time at 1 Mbit/s.
pub const IMAGE_TIMEOUT: Duration = Duration::from_secs(60);
/// Upper bound for `POST /api/chat/files`: the largest body arrives in time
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

/// Routes that accept a JSON body with `POST`, besides
/// `/api/nodes/{id}/scopes`, `/api/nodes/{id}/name`, `/api/nodes/{id}/bot-import`, and
/// `/api/devices/{id}/revoke`.
const JSON_ROUTES: &[&str] = &[
    "/api/pair",
    "/api/bots",
    "/api/bots/delete",
    "/api/nodes/pair",
    "/api/nodes/linked",
    "/api/telemetry",
    "/api/telemetry/report",
    "/api/notifications/preview",
    "/api/notifications/security",
    "/api/inbox/alerts",
    "/api/ai/accounts",
    "/api/ai/rename",
    "/api/ai/settings",
    "/api/ai/helper",
    "/api/ai/images",
    "/api/ai/approvals",
    "/api/ai/learning",
    "/api/ai/asking",
    "/api/ai/permissions",
    "/api/ai/remove",
    "/api/ai/models",
    "/api/ai/login",
    "/api/ai/cancel",
    "/api/chat/history",
    "/api/chat/context",
    "/api/chat/compact",
    "/api/chat/context/settings",
    "/api/chat/read",
    "/api/chat/search",
    "/api/chat/archived",
    "/api/chat/quotes",
    "/api/chat/rewind",
    "/api/chat/rewind/undo",
    "/api/chat/fork",
    "/api/chat/hidden",
    "/api/chat/auto-organize",
    "/api/connect/consent",
];

/// Shared state of the HTTP layer.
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
        let events = Events::new(pool.clone());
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

/// Bind State before axum extracts it. Only device endpoints use this
/// adapter: pairing and upgrades select by token and first frame instead.
/// The selected handler still authenticates the entire key.
#[derive(Clone)]
pub(crate) struct Account<H>(H);

pub(crate) fn account<H>(handler: H) -> Account<H> {
    Account(handler)
}

impl<H, T> Handler<T, AppState> for Account<H>
where
    H: Handler<T, AppState>,
    T: 'static,
{
    type Future = BoxFuture<'static, Response>;

    fn call(self, request: Request, state: AppState) -> Self::Future {
        Box::pin(async move {
            match accounts::routing::select(&state, request.headers()).await {
                Ok(selected) => self.0.call(request, selected.unwrap_or(state)).await,
                Err(error) => fault(error),
            }
        })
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
            "/api/accounts",
            get(account(accounts::api::get))
                .post(account(accounts::api::post))
                .fallback(method_not_allowed),
        )
        .route(
            "/api/social",
            get(account(accounts::social::get))
                .post(account(accounts::social::post))
                .fallback(method_not_allowed),
        )
        .route(
            "/api/federation",
            get(account(federation::settings::get))
                .post(account(federation::settings::post))
                .fallback(method_not_allowed),
        )
        .route(
            "/api/bots",
            get(account(api::bots))
                .post(account(api::create_bot))
                .fallback(method_not_allowed),
        )
        .route(
            "/api/bots/import",
            post(account(api::import_bot)).fallback(method_not_allowed),
        )
        .route(
            "/api/bots/delete",
            post(account(api::delete_bot)).fallback(method_not_allowed),
        )
        .route(
            "/api/bots/profile",
            post(account(documents::profile::handle)).fallback(method_not_allowed),
        )
        .route(
            "/api/people",
            get(account(people::get))
                .post(account(people::post))
                .fallback(method_not_allowed),
        )
        .route(
            "/api/people/pending",
            get(account(people::pending)).fallback(method_not_allowed),
        )
        .route(
            "/api/nodes",
            get(account(nodes::list)).fallback(method_not_allowed),
        )
        .route(
            "/api/nodes/pair",
            post(account(api::pair_node)).fallback(method_not_allowed),
        )
        .route(
            "/api/nodes/linked",
            get(account(api::linked_node))
                .post(account(api::invite_linked_node))
                .fallback(method_not_allowed),
        )
        .route(
            "/api/nodes/{id}/scopes",
            post(account(nodes::set_scopes)).fallback(method_not_allowed),
        )
        .route(
            "/api/nodes/{id}/name",
            post(account(nodes::set_name)).fallback(method_not_allowed),
        )
        .route(
            "/api/nodes/{id}/bot-import",
            post(account(nodes::bot_import)).fallback(method_not_allowed),
        )
        .route(
            "/api/nodes/{id}/screen",
            get(viewer::upgrade).fallback(method_not_allowed),
        )
        .route(
            "/api/nodes/{id}/browser/{bot}",
            get(browser::upgrade_node).fallback(method_not_allowed),
        )
        .route(
            "/api/browser/{bot}",
            get(browser::upgrade_default).fallback(method_not_allowed),
        )
        .route(
            "/api/sessions/{id}/screenshots",
            get(screenshots::upgrade).fallback(method_not_allowed),
        )
        .route(
            "/api/mcp/nodes/{id}",
            get(account(nodes::mcp::catalog)).fallback(method_not_allowed),
        )
        .route(
            "/api/devices",
            get(account(api::devices)).fallback(method_not_allowed),
        )
        .route(
            "/api/devices/{id}/revoke",
            post(account(api::revoke_device)).fallback(method_not_allowed),
        )
        .route(
            "/api/chat/history",
            post(account(api::chat_history)).fallback(method_not_allowed),
        )
        .route(
            "/api/chat/context",
            post(account(ai::compact::api::context)).fallback(method_not_allowed),
        )
        .route(
            "/api/chat/compact",
            post(account(ai::compact::api::compact)).fallback(method_not_allowed),
        )
        .route(
            "/api/chat/context/settings",
            post(account(ai::compact::api::settings)).fallback(method_not_allowed),
        )
        .route(
            "/api/chat/read",
            post(account(chat::read::post)).fallback(method_not_allowed),
        )
        .route(
            "/api/chat/search",
            post(account(chat::search::post)).fallback(method_not_allowed),
        )
        .route(
            "/api/chat/archived",
            post(account(chat::archived::post)).fallback(method_not_allowed),
        )
        .route(
            "/api/chat/quotes",
            post(account(chat::quote::post)).fallback(method_not_allowed),
        )
        .route(
            "/api/chat/rewind",
            post(account(chat::rewind::post)).fallback(method_not_allowed),
        )
        .route(
            "/api/chat/rewind/undo",
            post(account(chat::rewind::undo)).fallback(method_not_allowed),
        )
        .route(
            "/api/chat/fork",
            post(account(chat::fork::post)).fallback(method_not_allowed),
        )
        .route(
            "/api/chat/hidden",
            get(account(chat::hidden::get))
                .post(account(chat::hidden::post))
                .fallback(method_not_allowed),
        )
        .route(
            "/api/chat/auto-organize",
            get(account(chat::auto_organize::get))
                .post(account(chat::auto_organize::post))
                .fallback(method_not_allowed),
        )
        .route(
            "/api/chat/images",
            post(account(images::upload)).fallback(method_not_allowed),
        )
        .route(
            "/api/chat/images/{cursor}/{index}",
            get(account(images::read)).fallback(method_not_allowed),
        )
        .route(
            "/api/chat/files",
            post(account(files::upload)).fallback(method_not_allowed),
        )
        .route(
            "/api/chat/files/{cursor}",
            get(account(files::list)).fallback(method_not_allowed),
        )
        .route(
            "/api/chat/files/{cursor}/{index}",
            get(account(files::read)).fallback(method_not_allowed),
        )
        .route(
            "/api/telemetry",
            get(account(telemetry::get))
                .post(account(telemetry::set))
                .fallback(method_not_allowed),
        )
        .route(
            "/api/telemetry/report",
            post(account(telemetry::report)).fallback(method_not_allowed),
        )
        .route(
            "/api/inbox",
            get(account(inbox::get))
                .post(account(inbox::post))
                .fallback(method_not_allowed),
        )
        .route(
            "/api/inbox/alerts",
            get(account(notifications::policy::get))
                .post(account(notifications::policy::set))
                .fallback(method_not_allowed),
        )
        .route(
            "/api/notifications",
            get(account(notifications::get))
                .post(account(notifications::set))
                .fallback(method_not_allowed),
        )
        .route(
            "/api/notifications/security",
            get(account(notifications::security::get))
                .post(account(notifications::security::post))
                .fallback(method_not_allowed),
        )
        .route(
            "/api/notifications/web",
            get(account(notifications::get_web))
                .post(account(notifications::set_web))
                .fallback(method_not_allowed),
        )
        .route(
            "/api/notifications/binding",
            get(account(notifications::live::binding)).fallback(method_not_allowed),
        )
        .route(
            "/api/notifications/preview",
            post(account(notifications::live::preview)).fallback(method_not_allowed),
        )
        .route(
            "/api/ai",
            get(account(ai::data::list)).fallback(method_not_allowed),
        )
        .route(
            "/api/ai/accounts",
            post(account(ai::data::create)).fallback(method_not_allowed),
        )
        .route(
            "/api/ai/rename",
            post(account(ai::data::rename)).fallback(method_not_allowed),
        )
        .route(
            "/api/ai/settings",
            post(account(ai::data::settings)).fallback(method_not_allowed),
        )
        .route(
            "/api/ai/helper",
            get(account(ai::data::get_helper))
                .post(account(ai::data::set_helper))
                .fallback(method_not_allowed),
        )
        .route(
            "/api/ai/images",
            get(account(ai::data::images))
                .post(account(ai::data::set_images))
                .fallback(method_not_allowed),
        )
        .route(
            "/api/ai/approvals",
            get(account(ai::data::approvals))
                .post(account(ai::data::set_approvals))
                .fallback(method_not_allowed),
        )
        .route(
            "/api/ai/learning",
            get(account(ai::data::learning))
                .post(account(ai::data::set_learning))
                .fallback(method_not_allowed),
        )
        .route(
            "/api/ai/dreams",
            get(account(ai::data::dreams))
                .post(account(ai::data::ideas::handle))
                .fallback(method_not_allowed),
        )
        .route(
            "/api/ai/permissions",
            get(account(ai::data::permissions))
                .post(account(ai::data::set_permissions))
                .fallback(method_not_allowed),
        )
        .route(
            "/api/ai/asking",
            get(account(ai::tools::asking::preferences::get))
                .post(account(ai::tools::asking::preferences::set))
                .fallback(method_not_allowed),
        )
        .route(
            "/api/ai/remove",
            post(account(ai::data::remove)).fallback(method_not_allowed),
        )
        .route(
            "/api/ai/models",
            post(account(ai::catalog::handle)).fallback(method_not_allowed),
        )
        .route(
            "/api/ai/login",
            post(account(ai::login::handle)).fallback(method_not_allowed),
        )
        .route(
            "/api/ai/cancel",
            post(account(chat::cancel)).fallback(method_not_allowed),
        )
        .route(
            "/api/chat/tree",
            get(account(chat::tree::get))
                .post(account(chat::tree::post))
                .fallback(method_not_allowed),
        )
        .route(
            "/api/jobs/{id}",
            get(account(chat::job::api::get_one)).fallback(method_not_allowed),
        )
        .route(
            "/api/jobs/{id}/stop",
            post(account(chat::job::api::post_stop)).fallback(method_not_allowed),
        )
        .route(
            "/api/schedules",
            get(account(ai::tools::schedule::get))
                .post(account(ai::tools::schedule::handle))
                .fallback(method_not_allowed),
        )
        .route(
            "/api/skills",
            post(account(ai::tools::skill::device::handle)).fallback(method_not_allowed),
        )
        .route(
            "/api/manage",
            post(account(ai::tools::manage::handle)).fallback(method_not_allowed),
        )
        .route(
            "/api/documents",
            post(account(documents::handle)).fallback(method_not_allowed),
        )
        .route(
            "/api/mcp",
            get(account(mcp::get))
                .post(account(mcp::post))
                .fallback(method_not_allowed),
        )
        .route(
            "/api/mcp/oauth",
            get(account(mcp::oauth::get))
                .post(account(mcp::oauth::post))
                .fallback(method_not_allowed),
        )
        .route(
            "/api/integrations",
            get(account(integrations::api::get))
                .post(account(integrations::api::post))
                .fallback(method_not_allowed),
        )
        .route(
            "/api/vault",
            get(account(vault::get))
                .post(account(vault::post))
                .fallback(method_not_allowed),
        )
        .route(
            "/api/vault/requests",
            get(account(ai::tools::secret_input::get))
                .post(account(ai::tools::secret_input::post))
                .fallback(method_not_allowed),
        )
        .route(
            "/api/asking",
            get(account(ai::tools::asking::get))
                .post(account(ai::tools::asking::post))
                .fallback(method_not_allowed),
        )
        .route(
            "/api/channels",
            get(account(channels::api::get))
                .post(account(channels::api::post))
                .fallback(method_not_allowed),
        )
        .route("/ws", get(socket::upgrade).fallback(method_not_allowed))
        .route(
            "/rpc",
            get(crate::rpc::upgrade).fallback(method_not_allowed),
        )
        .merge(connect::routes())
        .route_layer(middleware::from_fn(guard));
    // Take a query, which `guard` refuses.
    let queried = Router::new()
        .route(
            "/api/usage",
            get(account(usage::api::get)).fallback(method_not_allowed),
        )
        .route(
            "/api/jobs",
            get(account(chat::job::api::get)).fallback(method_not_allowed),
        )
        .route(
            "/api/bot-waits",
            get(account(chat::waits::get)).fallback(method_not_allowed),
        )
        .route(
            "/api/bot-waits/{job_id}/reply",
            get(account(chat::waits::get_reply)).fallback(method_not_allowed),
        )
        .route_layer(middleware::from_fn(origin_guard));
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
                .post(account(mcp::oauth::native_callback))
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
        .merge(queried)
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

/// Checks shared by the API and socket routes: no query string, and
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
        .is_some_and(|client| {
            same_origin(request.headers(), client)
                && (!request.uri().path().starts_with("/api/vault")
                    || vault_transport(request.headers(), client))
        });
    if !same {
        return fault(Fault::Forbidden);
    }
    next.run(request).await
}

/// Only the admitted client address can qualify for plain HTTP, never
/// the Host. Require a valid Host even when the client omits Origin.
fn vault_transport(headers: &HeaderMap, client: &ClientAddr) -> bool {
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

/// Rejects oversized targets and request bodies (except on the `POST`
/// routes that read at most their [`body_limit`]), bounds handling time,
/// and adds the security headers to every response.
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
    } else if declares_body(&request) && !accepts_body(&request) {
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

/// [`MCP_OAUTH_TIMEOUT`] for the routes that wait for an authorization
/// server, [`INTEGRATIONS_TIMEOUT`] for the one that waits for an
/// integration provider, [`CHANNELS_TIMEOUT`] for the one that waits for a
/// chat platform, [`ACCOUNTS_TIMEOUT`] for account provisioning,
/// [`BOT_IMPORT_TIMEOUT`] for importing reviewed data and
/// [`NODE_IMPORT_TIMEOUT`] for node previews,
/// [`PEOPLE_TIMEOUT`] for shared room changes,
/// [`TREE_TIMEOUT`] for chat tree changes,
/// [`MANAGE_TIMEOUT`] for approved management requests,
/// [`CONNECT_TIMEOUT`] for the MCP endpoint, [`SECRET_REQUESTS_TIMEOUT`] for
/// secure form answers and login searches, [`VAULT_TIMEOUT`] for browsing
/// and changing Vault, [`IMAGE_TIMEOUT`] for picture uploads,
/// [`FILE_TIMEOUT`] for those of files, [`REQUEST_TIMEOUT`] for every other
/// request.
fn time_limit(request: &Request) -> Duration {
    let path = request.uri().path();
    if (request.method() == Method::POST && path == "/api/mcp/oauth")
        || (matches!(*request.method(), Method::GET | Method::POST)
            && path == mcp::oauth::CALLBACK_PATH)
    {
        MCP_OAUTH_TIMEOUT
    } else if request.method() == Method::POST && path == "/api/integrations" {
        INTEGRATIONS_TIMEOUT
    } else if request.method() == Method::POST && path == "/api/channels" {
        CHANNELS_TIMEOUT
    } else if request.method() == Method::POST && path == "/api/pair" {
        ACCOUNTS_TIMEOUT
    } else if request.method() == Method::POST && path == "/api/bots/import" {
        BOT_IMPORT_TIMEOUT
    } else if request.method() == Method::POST && numbered(path, "/api/nodes/", "/bot-import") {
        NODE_IMPORT_TIMEOUT
    } else if request.method() == Method::POST && path == "/api/people" {
        PEOPLE_TIMEOUT
    } else if request.method() == Method::POST && path == "/api/chat/tree" {
        TREE_TIMEOUT
    } else if request.method() == Method::POST
        && matches!(path, "/api/chat/rewind" | "/api/chat/fork")
    {
        BRANCH_TIMEOUT
    } else if request.method() == Method::POST && path == "/api/manage" {
        MANAGE_TIMEOUT
    } else if request.method() == Method::POST && path == connect::MCP_PATH {
        CONNECT_TIMEOUT
    } else if request.method() == Method::POST && path == "/api/vault/requests" {
        SECRET_REQUESTS_TIMEOUT
    } else if request.method() == Method::POST && path == "/api/vault" {
        VAULT_TIMEOUT
    } else if request.method() == Method::POST && path == "/api/chat/images" {
        IMAGE_TIMEOUT
    } else if request.method() == Method::POST && path == "/api/chat/files" {
        FILE_TIMEOUT
    } else {
        REQUEST_TIMEOUT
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

fn numbered(path: &str, prefix: &str, suffix: &str) -> bool {
    path.strip_prefix(prefix)
        .and_then(|rest| rest.strip_suffix(suffix))
        .is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
}

/// Largest body the `POST` route `path` takes, or `None` for a route that
/// takes no body.
fn body_limit(path: &str) -> Option<usize> {
    if path == "/api/documents" {
        Some(MAX_DOCUMENT_BYTES)
    } else if path == "/api/bots/profile" {
        Some(MAX_BOT_PROFILE_BYTES)
    } else if path == "/api/bots/import" {
        Some(MAX_BOT_IMPORT_BYTES)
    } else if path == "/api/manage" {
        Some(MAX_MANAGE_BYTES)
    } else if path == "/api/ai/settings" {
        Some(MAX_AI_SETTINGS_BYTES)
    } else if matches!(path, "/api/ai/dreams" | "/api/skills") {
        Some(MAX_IDEA_BYTES)
    } else if path == "/api/schedules" {
        Some(MAX_SCHEDULE_BYTES)
    } else if path == "/api/chat/tree" {
        Some(MAX_TREE_BYTES)
    } else if path == "/api/chat/archived" {
        Some(chat::archived::MAX_BYTES)
    } else if path == "/api/inbox" {
        Some(inbox::MAX_BYTES)
    } else if matches!(path, "/api/notifications" | "/api/notifications/web") {
        Some(MAX_NOTIFICATIONS_BYTES)
    } else if path == "/api/chat/images" {
        Some(images::MAX_BYTES)
    } else if path == "/api/chat/files" {
        Some(files::MAX_BODY)
    } else if path == "/api/mcp" {
        Some(MAX_MCP_BYTES)
    } else if path == "/api/mcp/oauth" || path == mcp::oauth::CALLBACK_PATH {
        Some(MAX_MCP_OAUTH_BYTES)
    } else if path == "/api/integrations" {
        Some(MAX_INTEGRATIONS_BYTES)
    } else if matches!(path, "/api/vault" | "/api/vault/requests") {
        Some(vault::MAX_BYTES)
    } else if path == "/api/asking" {
        Some(ai::tools::asking::MAX_BYTES)
    } else if path == "/api/channels" {
        Some(MAX_CHANNELS_BYTES)
    } else if path == "/api/accounts" {
        Some(MAX_ACCOUNTS_BYTES)
    } else if path == "/api/social" {
        Some(MAX_SOCIAL_BYTES)
    } else if path == "/api/federation" {
        Some(federation::settings::MAX_BYTES)
    } else if path == federation::EXCHANGE {
        Some(federation::MAX_BYTES)
    } else if matches!(path, "/api/people" | "/api/people/exchange") {
        Some(MAX_PEOPLE_BYTES)
    } else if path == connect::MCP_PATH || path == "/api/connect" {
        Some(MAX_CONNECT_BYTES)
    } else if path == "/oauth/register" || path == "/oauth/token" {
        Some(MAX_OAUTH_BYTES)
    } else if ingress::is_hook(path) {
        Some(channels::webhook::MAX_BYTES)
    } else if numbered(path, "/api/nodes/", "/scopes") {
        Some(MAX_NODE_GRANT_BYTES)
    } else if numbered(path, "/api/nodes/", "/bot-import") {
        Some(MAX_NODE_IMPORT_BYTES)
    } else if JSON_ROUTES.contains(&path)
        || numbered(path, "/api/nodes/", "/name")
        || numbered(path, "/api/devices/", "/revoke")
        || numbered(path, "/api/jobs/", "/stop")
    {
        Some(MAX_JSON_BYTES)
    } else {
        None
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
    fn a_slow_list_of_a_vaults_items_is_not_cut_off() {
        let limit = |method: Method, path: &str| {
            let request = Request::builder()
                .method(method)
                .uri(path)
                .body(axum::body::Body::empty())
                .expect("test request is well formed");
            time_limit(&request)
        };
        let items = croffle_provider::Browse::Items {
            vault: String::new(),
        };
        let slowest = items.limit() + vault::providers::LINK;
        assert!(limit(Method::POST, "/api/vault") >= slowest + REQUEST_TIMEOUT);
        assert_eq!(limit(Method::GET, "/api/vault"), REQUEST_TIMEOUT);
        assert_eq!(
            limit(Method::POST, "/api/vault/requests"),
            SECRET_REQUESTS_TIMEOUT
        );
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
        assert!(accepts_body(&req(
            Method::POST,
            "/api/bots/delete",
            Some("1024")
        )));
        assert!(!accepts_body(&req(
            Method::POST,
            "/api/bots/delete",
            Some("1025")
        )));
        assert!(!accepts_body(&req(Method::POST, "/api/pair", Some("1025"))));
        assert!(!accepts_body(&req(Method::POST, "/api/pair", Some("+1"))));
        assert!(!accepts_body(&req(Method::GET, "/api/bots", Some("1"))));
        assert!(!accepts_body(&req(Method::POST, "/healthz", Some("1"))));
        assert!(!accepts_body(&req(Method::POST, "/api/pair/", Some("1"))));
        let documents = MAX_DOCUMENT_BYTES.to_string();
        let over = (MAX_DOCUMENT_BYTES + 1).to_string();
        assert!(accepts_body(&req(
            Method::POST,
            "/api/documents",
            Some(&documents)
        )));
        assert!(!accepts_body(&req(
            Method::POST,
            "/api/documents",
            Some(&over)
        )));
        assert!(!accepts_body(&req(
            Method::GET,
            "/api/documents",
            Some("1")
        )));
        assert!(!accepts_body(&req(
            Method::POST,
            "/api/documents/",
            Some("1")
        )));
        assert!(!accepts_body(&req(Method::POST, "/api/bots", Some("1025"))));
        assert!(accepts_body(&req(
            Method::POST,
            "/api/bots/profile",
            Some(&MAX_BOT_PROFILE_BYTES.to_string())
        )));
        assert!(!accepts_body(&req(
            Method::POST,
            "/api/bots/profile",
            Some(&(MAX_BOT_PROFILE_BYTES + 1).to_string())
        )));
        let settings = MAX_AI_SETTINGS_BYTES.to_string();
        let over = (MAX_AI_SETTINGS_BYTES + 1).to_string();
        assert!(accepts_body(&req(
            Method::POST,
            "/api/ai/settings",
            Some(&settings)
        )));
        assert!(!accepts_body(&req(
            Method::POST,
            "/api/ai/settings",
            Some(&over)
        )));
        assert!(!accepts_body(&req(
            Method::GET,
            "/api/ai/settings",
            Some("1")
        )));
        let tree = MAX_TREE_BYTES.to_string();
        let over = (MAX_TREE_BYTES + 1).to_string();
        assert!(accepts_body(&req(
            Method::POST,
            "/api/chat/tree",
            Some(&tree)
        )));
        assert!(!accepts_body(&req(
            Method::POST,
            "/api/chat/tree",
            Some(&over)
        )));
        assert!(!accepts_body(&req(
            Method::GET,
            "/api/chat/tree",
            Some("1")
        )));
        let mcp = MAX_MCP_BYTES.to_string();
        let over = (MAX_MCP_BYTES + 1).to_string();
        assert!(accepts_body(&req(Method::POST, "/api/mcp", Some(&mcp))));
        assert!(!accepts_body(&req(Method::POST, "/api/mcp", Some(&over))));
        assert!(!accepts_body(&req(Method::GET, "/api/mcp", Some("1"))));
        assert!(!accepts_body(&req(Method::POST, "/api/mcp/", Some("1"))));
        let oauth = MAX_MCP_OAUTH_BYTES.to_string();
        let over = (MAX_MCP_OAUTH_BYTES + 1).to_string();
        assert!(accepts_body(&req(
            Method::POST,
            "/api/mcp/oauth",
            Some(&oauth)
        )));
        assert!(!accepts_body(&req(
            Method::POST,
            "/api/mcp/oauth",
            Some(&over)
        )));
        for (path, limit) in [
            ("/api/ai/dreams", MAX_IDEA_BYTES),
            ("/api/schedules", MAX_SCHEDULE_BYTES),
            ("/api/skills", MAX_IDEA_BYTES),
            ("/api/nodes/12/scopes", MAX_NODE_GRANT_BYTES),
            ("/api/jobs/12/stop", MAX_JSON_BYTES),
            ("/api/mcp/oauth/callback", MAX_MCP_OAUTH_BYTES),
            ("/api/manage", MAX_MANAGE_BYTES),
            ("/api/inbox", inbox::MAX_BYTES),
            ("/api/notifications", MAX_NOTIFICATIONS_BYTES),
            ("/api/notifications/web", MAX_NOTIFICATIONS_BYTES),
            ("/api/notifications/security", MAX_JSON_BYTES),
            ("/api/integrations", MAX_INTEGRATIONS_BYTES),
            ("/api/asking", ai::tools::asking::MAX_BYTES),
            ("/api/channels", MAX_CHANNELS_BYTES),
            ("/api/accounts", MAX_ACCOUNTS_BYTES),
            ("/api/social", MAX_SOCIAL_BYTES),
            ("/api/federation", federation::settings::MAX_BYTES),
            ("/api/federation/exchange", federation::MAX_BYTES),
            ("/api/people", MAX_PEOPLE_BYTES),
            ("/api/people/exchange", MAX_PEOPLE_BYTES),
            ("/api/chat/context", MAX_JSON_BYTES),
            ("/api/chat/compact", MAX_JSON_BYTES),
            ("/api/chat/context/settings", MAX_JSON_BYTES),
            ("/api/chat/read", MAX_JSON_BYTES),
            ("/api/chat/search", MAX_JSON_BYTES),
            ("/api/chat/archived", chat::archived::MAX_BYTES),
            ("/api/chat/quotes", MAX_JSON_BYTES),
            ("/api/chat/rewind", MAX_JSON_BYTES),
            ("/api/chat/rewind/undo", MAX_JSON_BYTES),
            ("/api/chat/fork", MAX_JSON_BYTES),
            ("/api/chat/hidden", MAX_JSON_BYTES),
            ("/api/chat/auto-organize", MAX_JSON_BYTES),
            ("/api/chat/images", images::MAX_BYTES),
            ("/api/chat/files", files::MAX_BODY),
            ("/mcp", MAX_CONNECT_BYTES),
            ("/api/connect", MAX_CONNECT_BYTES),
            ("/oauth/register", MAX_OAUTH_BYTES),
            ("/oauth/token", MAX_OAUTH_BYTES),
            (
                "/hooks/0123456789abcdef0123456789abcdef",
                channels::webhook::MAX_BYTES,
            ),
        ] {
            let over = (limit + 1).to_string();
            assert!(
                accepts_body(&req(Method::POST, path, Some(&limit.to_string()))),
                "{path}"
            );
            assert!(
                !accepts_body(&req(Method::POST, path, Some(&over))),
                "{path}"
            );
            assert!(!accepts_body(&req(Method::GET, path, Some("1"))), "{path}");
        }
        for path in [
            "/mcp/oauth/connected",
            "/mcp/oauth/failed",
            "/api/notifications/binding",
            "/api/people/pending",
            "/api/usage",
        ] {
            assert!(!accepts_body(&req(Method::GET, path, Some("1"))), "{path}");
            assert!(!accepts_body(&req(Method::POST, path, Some("1"))), "{path}");
        }
        for path in [
            "/api/telemetry",
            "/api/telemetry/report",
            "/api/notifications/preview",
            "/api/inbox/alerts",
            "/api/ai/accounts",
            "/api/ai/rename",
            "/api/ai/helper",
            "/api/ai/images",
            "/api/ai/approvals",
            "/api/ai/learning",
            "/api/ai/asking",
            "/api/ai/permissions",
            "/api/ai/remove",
            "/api/ai/models",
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
            "/api/telemetry/",
            "/api/people/",
            "/api/people/exchange/",
            "/api/federation/",
            "/api/federation/exchange/",
            "/api/inbox/",
            "/api/inbox/alerts/",
            "/api/notifications/",
            "/api/notifications/web/",
            "/api/notifications/binding/",
            "/api/notifications/preview/",
            "/api/ai",
            "/api/ai/",
            "/api/ai/login/",
            "/api/ai/accounts/1",
        ] {
            assert!(!accepts_body(&req(Method::POST, path, Some("1"))), "{path}");
        }
        assert!(accepts_body(&req(
            Method::POST,
            "/api/nodes/12/name",
            Some("1024")
        )));
        for path in [
            "/api/nodes//scopes",
            "/api/nodes/x/scopes",
            "/api/nodes/1/2/scopes",
            "/api/nodes/1/screen",
            "/api/nodes/1/browser/2",
            "/api/browser/2",
            "/api/sessions/2/screenshots",
            "/api/chat/images/2/0",
            "/api/chat/files/2",
            "/api/chat/files/2/0",
            "/api/mcp/nodes/1",
            "/api/nodes",
            "/node",
            "/hooks/0123456789abcdef",
            "/hooks/0123456789abcdef0123456789abcdef/",
        ] {
            assert!(!accepts_body(&req(Method::POST, path, Some("1"))), "{path}");
        }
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
