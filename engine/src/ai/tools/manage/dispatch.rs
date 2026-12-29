//! What an approved `/manage` request does: one fixed operation, run by the
//! handler of its own HTTP route as the device that approved it.
//!
//! A request is `{"op":"…","id"?:n,"body"?:{…},"credentials"?:true}`. [`OPS`]
//! names every operation; nothing in a request can name a route or a header.
//! `id` is the ID in the route's path, for the operations that have one, and
//! `body` the documented body of the route's `POST`. Every handler checks the
//! device key, its limits, and its input as it does for the app, within that
//! route's time limit. Four things differ:
//!
//! - `change_channels` also takes `{"op":"patch","id":"…","revision":n,
//!   "config":{…}}`, which changes only the given fields of the stored
//!   configuration, at any depth. A list is replaced as a whole, and `null`
//!   for a room in `overrides` removes its rules.
//! - A read takes `"page":{"offset":n,"part"?:n}` in its body, also one
//!   without any other body. Its answer keeps within [`MAX_DOC_ANSWER`]; what
//!   does not fit follows at its `next_page`. The entries of all its lists
//!   count as one sequence. An entry too large for any page comes in pieces
//!   of its JSON text, as `"partial":{"list":"…","json":"…"}`.
//! - `local` runs nothing here: its body, one of the actions of [`local`],
//!   goes to the approving device. Whether that device carried it out is not
//!   known yet when [`Plan::run`] answers.
//! - The start of an MCP sign-in is only its beginning: how that sign-in ends
//!   reaches the `completion` given to [`Plan::run`].
//!
//! Where [`setup`](super::setup) skips the approval, [`Plan::set_up`] and,
//! for a lookup, [`Plan::look_up`] run the requests it covers for the turn's
//! device instead, with the code their routes share but no request of that
//! device. [`Plan::unasked`] classifies every operation by what its handler
//! does.
//!
//! Secrets pass one way, each to one place. A body never holds one:
//! [`Plan::parse`] refuses a secret-named key at any depth, and text that
//! looks like a credential. [`Plan::review`] names the fields the user has
//! to fill in, fixed by the operation, and [`Plan::run`] takes exactly those
//! and puts them only where that operation needs them. What is for the user
//! alone, a sign-in URL, a code, or a pairing token, is only in the response
//! to the device; the model learns which of them were shown.

mod local;
#[cfg(test)]
mod tests;

use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::extract::{Path, Request, State};
use axum::http::StatusCode;
use axum::http::header::{self, HeaderMap, HeaderValue};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sqlx::{Postgres, Transaction};
use tokio::sync::oneshot;
use tokio::time;

use super::setup::{Registry, Unasked};
use crate::accounts;
use crate::ai::tools::{Context, MAX_DOC_ANSWER, cut, parse, schedule, size};
use crate::ai::{catalog, data, login};
use crate::channels::{self, registry};
use crate::http::{
    AppState, CHANNELS_TIMEOUT, INTEGRATIONS_TIMEOUT, MCP_OAUTH_TIMEOUT, REQUEST_TIMEOUT,
    TREE_TIMEOUT,
};
use crate::ingress::ClientAddr;
use crate::settings::{self, McpStdio, present};
use crate::{Fault, api, chat, connect, guard, integrations, mcp, node_wire, nodes, telemetry};

/// Bytes kept free for `next_page`, and for the frame of a `partial`.
const PAGE_MARKS: usize = 96;
/// Endings, in lower case and without punctuation, of the keys of a secret.
const SECRET_KEYS: [&str; 14] = [
    "token",
    "tokens",
    "secret",
    "secrets",
    "password",
    "passwd",
    "passphrase",
    "apikey",
    "accesskey",
    "privatekey",
    "signingkey",
    "credential",
    "credentials",
    "authorization",
];
/// What a handler answers for the user's eyes only.
const PRIVATE: [&str; 3] = ["url", "code", "token"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Bots,
    Nodes,
    Devices,
    Chats,
    Ai,
    Helper,
    Approvals,
    Learning,
    Telemetry,
    Mcp,
    McpOauth,
    McpNode,
    Integrations,
    Channels,
    CreateBot,
    PairNode,
    NodeScopes,
    NodeName,
    RevokeDevice,
    Chat,
    History,
    CancelTurn,
    Schedules,
    AddAccount,
    RenameAccount,
    RemoveAccount,
    Models,
    Login,
    SetAi,
    SetHelper,
    SetApprovals,
    SetLearning,
    SetTelemetry,
    ChangeMcp,
    ChangeMcpOauth,
    ChangeIntegrations,
    ChangeChannels,
    ConnectedApps,
    Local,
}

const OPS: &[(&str, Op)] = &[
    ("bots", Op::Bots),
    ("nodes", Op::Nodes),
    ("devices", Op::Devices),
    ("chats", Op::Chats),
    ("ai", Op::Ai),
    ("helper", Op::Helper),
    ("approvals", Op::Approvals),
    ("learning", Op::Learning),
    ("telemetry", Op::Telemetry),
    ("mcp", Op::Mcp),
    ("mcp_oauth", Op::McpOauth),
    ("mcp_node", Op::McpNode),
    ("integrations", Op::Integrations),
    ("channels", Op::Channels),
    ("create_bot", Op::CreateBot),
    ("pair_node", Op::PairNode),
    ("node_scopes", Op::NodeScopes),
    ("node_name", Op::NodeName),
    ("revoke_device", Op::RevokeDevice),
    ("chat", Op::Chat),
    ("history", Op::History),
    ("cancel_turn", Op::CancelTurn),
    ("schedules", Op::Schedules),
    ("add_account", Op::AddAccount),
    ("rename_account", Op::RenameAccount),
    ("remove_account", Op::RemoveAccount),
    ("models", Op::Models),
    ("login", Op::Login),
    ("set_ai", Op::SetAi),
    ("set_helper", Op::SetHelper),
    ("set_approvals", Op::SetApprovals),
    ("set_learning", Op::SetLearning),
    ("set_telemetry", Op::SetTelemetry),
    ("change_mcp", Op::ChangeMcp),
    ("change_mcp_oauth", Op::ChangeMcpOauth),
    ("change_integrations", Op::ChangeIntegrations),
    ("change_channels", Op::ChangeChannels),
    ("connected_apps", Op::ConnectedApps),
    ("local", Op::Local),
];

impl Op {
    /// Whether its route is a `GET`.
    fn gets(self) -> bool {
        matches!(
            self,
            Self::Bots
                | Self::Nodes
                | Self::Devices
                | Self::Chats
                | Self::Ai
                | Self::Helper
                | Self::Approvals
                | Self::Learning
                | Self::Telemetry
                | Self::Mcp
                | Self::McpOauth
                | Self::McpNode
                | Self::Integrations
                | Self::Channels
        )
    }

    /// Whether its route has an ID in its path.
    fn numbered(self) -> bool {
        matches!(
            self,
            Self::McpNode | Self::NodeScopes | Self::NodeName | Self::RevokeDevice
        )
    }

    /// Whether its route's body is `{}`.
    fn empty(self) -> bool {
        matches!(self, Self::PairNode | Self::RevokeDevice)
    }

    /// The field that selects what a route with several changes does, and
    /// the values known here: what a new one answers has to be reviewed
    /// before a model may see it.
    fn verbs(self) -> Option<(&'static str, &'static [&'static str])> {
        let verbs: (_, &[_]) = match self {
            Self::Login => ("action", &["start", "poll", "submit", "cancel", "check"]),
            Self::Chat => (
                "op",
                &[
                    "chat",
                    "folder",
                    "rename",
                    "move",
                    "reorder",
                    "pin",
                    "archive",
                    "organize",
                    "undo_organize",
                ],
            ),
            Self::Schedules => ("op", &["list", "cancel"]),
            Self::ChangeMcp => ("op", &["add", "update", "assign", "remove"]),
            Self::ChangeMcpOauth => ("op", &["start", "cancel", "disconnect"]),
            Self::ChangeIntegrations => (
                "op",
                &[
                    "add_profile",
                    "replace_key",
                    "remove_profile",
                    "apps",
                    "existing",
                    "import",
                    "start",
                    "poll",
                    "finish",
                    "cancel",
                    "assign",
                    "rename",
                    "disconnect",
                ],
            ),
            Self::ChangeChannels => ("op", &["save", "patch", "remove", "test"]),
            Self::ConnectedApps => (
                "op",
                &[
                    "get",
                    "permissions",
                    "disconnect",
                    "send",
                    "reply",
                    "dismiss",
                ],
            ),
            _ => return None,
        };
        Some(verbs)
    }

    /// The time limit of its route.
    fn limit(self) -> Duration {
        match self {
            Self::Chat => TREE_TIMEOUT,
            Self::ChangeMcpOauth => MCP_OAUTH_TIMEOUT,
            Self::ChangeIntegrations => INTEGRATIONS_TIMEOUT,
            Self::ChangeChannels => CHANNELS_TIMEOUT,
            _ => REQUEST_TIMEOUT,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Asked {
    op: String,
    #[serde(default, deserialize_with = "present")]
    id: Option<i64>,
    #[serde(default, deserialize_with = "present")]
    body: Option<Map<String, Value>>,
    #[serde(default, deserialize_with = "present")]
    credentials: Option<bool>,
}

/// Where an answer goes on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Page {
    /// Entries of the answer's lists to skip.
    offset: usize,
    /// Bytes to skip of the JSON text of the entry there.
    #[serde(default, skip_serializing_if = "is_zero")]
    part: usize,
}

fn is_zero(part: &usize) -> bool {
    *part == 0
}

/// A change of some fields of a stored channel configuration.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Patch {
    id: String,
    revision: i64,
    config: Map<String, Value>,
}

impl Patch {
    fn read(mut body: Map<String, Value>) -> Result<Self, Fault> {
        body.remove("op");
        parse(Value::Object(body))
    }

    /// `stored` with the change made.
    fn onto(mut self, mut stored: Value) -> Value {
        // No field of a configuration is nullable, but a room's rules can
        // only be removed by name.
        if let Some(Value::Object(rooms)) = self.config.get_mut("overrides") {
            rooms.retain(|room, rules| {
                if rules.is_null()
                    && let Some(Value::Object(kept)) = stored.get_mut("overrides")
                {
                    kept.remove(room);
                }
                !rules.is_null()
            });
        }
        merge(&mut stored, Value::Object(self.config));
        stored
    }
}

fn merge(stored: &mut Value, change: Value) {
    match (stored, change) {
        (Value::Object(stored), Value::Object(change)) => {
            for (name, value) in change {
                merge(stored.entry(name).or_insert(Value::Null), value);
            }
        }
        (stored, change) => *stored = change,
    }
}

/// A checked request. Not `Debug`: what it holds is for the approval alone.
pub(super) struct Plan {
    name: &'static str,
    op: Op,
    id: Option<i64>,
    body: Map<String, Value>,
    /// What the user has to enter to approve it.
    fields: &'static [&'static str],
    /// Set for a read.
    page: Option<Page>,
}

impl Plan {
    /// `Invalid` for anything but a complete request of a known operation,
    /// and for one that carries a secret.
    pub(super) fn parse(request: Value) -> Result<Self, Fault> {
        if !request.is_object() {
            return Err(Fault::Invalid);
        }
        let Asked {
            op: name,
            id,
            body,
            credentials,
        } = parse(request)?;
        let &(name, op) = OPS
            .iter()
            .find(|(known, _)| *known == name)
            .ok_or(Fault::Invalid)?;
        if op.numbered() != id.is_some()
            || id.is_some_and(|id| id <= 0)
            || credentials == Some(false)
            || (body.is_none() && !op.gets() && !op.empty())
        {
            return Err(Fault::Invalid);
        }
        let mut body = body.unwrap_or_default();
        body.iter()
            .try_for_each(|(name, value)| clean(name, value))?;
        if op == Op::ChangeChannels
            && let Some(permissions) = body
                .get("config")
                .and_then(Value::as_object)
                .and_then(|config| config.get("permissions"))
        {
            serde_json::from_value::<registry::Config>(json!({"permissions": permissions}))
                .map_err(|_| Fault::Invalid)?;
        }
        let verb = match op.verbs() {
            None => "",
            Some((field, known)) => {
                let verb = body.get(field).and_then(Value::as_str);
                known
                    .iter()
                    .copied()
                    .find(|known| Some(*known) == verb)
                    .ok_or(Fault::Invalid)?
            }
        };
        if op == Op::ChangeChannels
            && verb == "save"
            && body.get("id").is_none_or(Value::is_null)
            && body.get("revision").is_none_or(Value::is_null)
            && let Some(config) = body.get_mut("config")
        {
            registry::open_answer_defaults(config);
        }
        let reads = op.gets()
            || matches!(op, Op::History | Op::Models)
            || matches!(
                (op, verb),
                (Op::Schedules, "list")
                    | (Op::ChangeIntegrations, "apps" | "existing")
                    | (Op::ConnectedApps, "get")
            );
        let page = match body.get("page") {
            Some(page) if reads => Some(parse(page.clone())?),
            // There it names a page of Settings.
            Some(_) if op != Op::Local => return Err(Fault::Invalid),
            _ => reads.then(Page::default),
        };
        if (op.gets() || op.empty()) && body.keys().any(|field| field != "page") {
            return Err(Fault::Invalid);
        }
        match (op, verb) {
            (Op::ChangeMcp, "add" | "update") => {
                // Its arguments can hold a secret that no single one shows.
                if let Some(program) = body.get("stdio") {
                    parse::<McpStdio>(program.clone())?.validate()?;
                }
            }
            (Op::ChangeChannels, "patch") => {
                Patch::read(body.clone())?;
            }
            (Op::Local, _) => body = local::checked(body)?,
            _ => {}
        }
        // Without a chat its route takes what only a person may ask for.
        if op == Op::Schedules && !body.contains_key("session_id") {
            return Err(Fault::Invalid);
        }
        let fields = fields(op, verb, &body, credentials.is_some())?;
        if credentials.is_some() && fields.is_empty() {
            return Err(Fault::Invalid);
        }
        Ok(Self {
            name,
            op,
            id,
            body,
            fields,
            page,
        })
    }

    pub(super) fn op(&self) -> &'static str {
        self.name
    }

    /// What lets [`set_up`](Self::set_up) or [`look_up`](Self::look_up) run
    /// this request without a card. Other requests always wait for a device.
    ///
    /// A [`Unasked::Lookup`] has a handler that stores nothing, changes
    /// nothing elsewhere, moves no sign-in on, and answers no secret. Every
    /// operation is named, and only a verb named here skips the card, so that
    /// a new one of either asks until it is classified.
    pub(super) fn unasked(&self) -> Option<Unasked> {
        match self.op {
            Op::Bots => Some(Unasked::Permitted),
            Op::Mcp | Op::McpOauth | Op::ChangeMcp => Some(Unasked::Setup(Registry::Mcp)),
            Op::Integrations => Some(Unasked::Setup(Registry::Integrations)),
            Op::ChangeIntegrations if self.verb() == "rename" => {
                Some(Unasked::Setup(Registry::Integrations))
            }
            Op::Nodes
            | Op::Devices
            | Op::Chats
            | Op::Ai
            | Op::Helper
            | Op::Approvals
            | Op::Learning
            | Op::Telemetry
            // Asks the node for names it knows, and starts nothing there.
            | Op::McpNode
            | Op::Channels
            | Op::History
            // Asks the account's CLI, without a prompt or a turn.
            | Op::Models => Some(Unasked::Lookup),
            Op::Schedules if self.verb() == "list" => Some(Unasked::Lookup),
            Op::ConnectedApps if self.verb() == "get" => Some(Unasked::Lookup),
            // What the stored rules would do with a message; sends nothing.
            Op::ChangeChannels if self.verb() == "test" => Some(Unasked::Lookup),
            // Only `GET`s at the provider.
            Op::ChangeIntegrations if matches!(self.verb(), "apps" | "existing") => {
                Some(Unasked::Lookup)
            }
            // Also what sounds like a look at a sign-in: `check` of `login`
            // stores the account's status, its `poll` answers the link and
            // code, and `poll` of `change_integrations` moves the attempt on.
            Op::CreateBot
            | Op::PairNode
            | Op::NodeScopes
            | Op::NodeName
            | Op::RevokeDevice
            | Op::Chat
            | Op::CancelTurn
            | Op::Schedules
            | Op::AddAccount
            | Op::RenameAccount
            | Op::RemoveAccount
            | Op::Login
            | Op::SetAi
            | Op::SetHelper
            | Op::SetApprovals
            | Op::SetLearning
            | Op::SetTelemetry
            | Op::ChangeMcpOauth
            | Op::ChangeIntegrations
            | Op::ChangeChannels
            | Op::ConnectedApps
            | Op::Local => None,
        }
    }

    /// Whether it starts the sign-in to an MCP server.
    pub(super) fn signs_in(&self) -> bool {
        self.op == Op::ChangeMcpOauth && self.verb() == "start"
    }

    /// Whether it changes nothing: a read, or a look at how something goes or
    /// would go.
    pub(super) fn only_reads(&self) -> bool {
        self.page.is_some()
            || matches!(
                (self.op, self.verb()),
                (Op::Login, "poll" | "check")
                    | (Op::ChangeIntegrations, "poll")
                    | (Op::ChangeChannels, "test")
            )
    }

    /// Runs the request in `tx` for the turn's device and answers what the
    /// model may know. The caller locked the registry, if any, and checked the
    /// bot's rights. `None` and nothing done when a device must approve it.
    pub(super) async fn set_up(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        context: &Context<'_>,
    ) -> Result<Option<Value>, Fault> {
        let device = context.device;
        let answer = match self.op {
            Op::Bots => json!({"bots": chat::bots(&mut **tx).await?}),
            Op::Mcp => json_of(mcp::registered(tx).await?)?,
            Op::ChangeMcp => {
                let listed = mcp::transport::Listed::for_pool(context.pool);
                let body = Value::Object(self.body.clone());
                let Some(registry) = mcp::set_up(tx, device, body, listed).await? else {
                    return Ok(None);
                };
                json_of(registry)?
            }
            Op::McpOauth => mcp::sign_ins(tx).await?,
            Op::Integrations => integrations::api::overview_in(tx).await?,
            Op::ChangeIntegrations => integrations::api::rename_in(tx, device, &self.body).await?,
            _ => return Ok(None),
        };
        self.told(answer).map(Some)
    }

    /// Reads what an [`Unasked::Lookup`] asks for as its route does for the
    /// turn's device, within that route's time limit, and answers what the
    /// model may know. The caller checked the bot's rights, and checks them
    /// again before it passes the answer on.
    pub(super) async fn look_up(&self, context: &Context<'_>) -> Result<Value, Fault> {
        let accounts = accounts::for_pool(context.pool).ok_or(Fault::Unavailable)?;
        let state = accounts.workspace(&accounts.id().await?).await?;
        let read = time::timeout(self.op.limit(), self.read(&state, context.device));
        self.told(read.await.map_err(|_| Fault::Unavailable)??)
    }

    /// The answer of the route of an [`Unasked::Lookup`].
    async fn read(&self, state: &AppState, device: i64) -> Result<Value, Fault> {
        let pool = &state.pool;
        let mut body = self.body.clone();
        body.remove("page");
        match self.op {
            Op::Nodes => {
                // The model knows every scope, as in `request`.
                let (nodes, browser) = nodes::listed(state, true).await?;
                Ok(json!({"nodes": json_of(nodes)?, "default_browser": browser}))
            }
            Op::Devices => json_of(api::listed_devices(state).await?),
            Op::Chats => json_of(chat::tree::load(state).await?),
            Op::Ai => json_of(data::listing(pool).await?),
            Op::Helper => json_of(data::helper(pool).await?),
            Op::Approvals => json_of(data::approval_listing(state).await?),
            Op::Learning => json_of(data::learning_listing(pool).await?),
            Op::Telemetry => json_of(telemetry::status(state).await?),
            Op::McpNode => {
                let node = self.id.ok_or(Fault::Invalid)?;
                Ok(json!({"stdio": state.nodes.mcp_stdio(pool, device, node).await?}))
            }
            Op::Channels => json_of(channels::api::overview(state).await?),
            Op::History => json_of(api::history(state, Value::Object(body)).await?),
            Op::Models => catalog::look(state, Value::Object(body)).await,
            Op::Schedules => schedule::manage(pool, device, body).await,
            Op::ConnectedApps => connect::manage::get(pool, device, body).await,
            Op::ChangeChannels => json_of(channels::api::test(pool, Value::Object(body)).await?),
            Op::ChangeIntegrations => integrations::api::look(state, &body).await,
            _ => Err(Fault::Unavailable),
        }
    }

    /// What the model learns of the route's `answer`: a page of a read, or
    /// the receipt of a change.
    fn told(&self, answer: Value) -> Result<Value, Fault> {
        match (self.page, answer) {
            (Some(page), answer) => paged(self.shown(answer), page),
            (None, Value::Object(answer)) => Ok(self.receipt(answer).0),
            (None, _) => Err(Fault::Unavailable),
        }
    }

    /// Everything the user decides on:
    /// `{"request":{"op","id"?,"body"?,"credentials"?},"fields":["…"]}`.
    pub(super) fn review(&self) -> Value {
        let mut request = Map::new();
        request.insert("op".to_owned(), self.name.into());
        if let Some(id) = self.id {
            request.insert("id".to_owned(), id.into());
        }
        if !self.body.is_empty() {
            request.insert("body".to_owned(), Value::Object(self.body.clone()));
        }
        if !self.fields.is_empty() {
            request.insert("credentials".to_owned(), true.into());
        }
        json!({"request": request, "fields": self.fields})
    }

    /// Runs the request for the device whose key is in `headers`, with the
    /// `values` it entered, exactly the fields [`review`](Self::review)
    /// names. Answers what the model may know, and the response to the
    /// device: `{"ok":true,"private"?:{…},"local"?:{…}}` with the cookies of
    /// the route. A refusal of the route is its fault. `completion` is for the
    /// start of an MCP sign-in alone ([`signs_in`](Self::signs_in)); see
    /// [`mcp::oauth::post_with_completion`].
    pub(super) async fn run(
        &self,
        state: AppState,
        headers: HeaderMap,
        client: ClientAddr,
        values: Value,
        completion: Option<oneshot::Sender<bool>>,
    ) -> Result<(Value, Response), Fault> {
        let entered = self.entered(values)?;
        if self.op == Op::Local {
            api::device(&state, &headers).await?;
            let answer = json!({"ok": true, "local": self.body});
            let sent = json!({"sent_to_device": true});
            return Ok((sent, api::respond(StatusCode::OK, &answer)));
        }
        let pool = state.pool.clone();
        let answered = time::timeout(self.op.limit(), async {
            let body = self.sent(&state, &headers, entered).await?;
            let request = request(headers, client, &body)?;
            Ok::<_, Fault>(self.call(State(state), request, completion).await)
        })
        .await
        .map_err(|_| Fault::Unavailable)??;
        let (parts, body) = answered.into_parts();
        refused(parts.status)?;
        // The engine's own answer, bounded by what it stores.
        let bytes = to_bytes(body, usize::MAX)
            .await
            .map_err(|_| Fault::Unavailable)?;
        let answer: Value = serde_json::from_slice(&bytes).map_err(|_| Fault::Unavailable)?;
        if let Some(page) = self.page {
            let mut answer = self.shown(answer);
            if self.op == Op::Nodes {
                let browser = parts.headers.contains_key(nodes::BROWSER_HEADER);
                answer.insert("default_browser".to_owned(), browser.into());
            }
            let answer = paged(answer, page)?;
            return Ok((answer, api::respond(StatusCode::OK, &json!({"ok": true}))));
        }
        let Value::Object(answer) = answer else {
            return Err(Fault::Unavailable);
        };
        let (mut answer, private) = self.receipt(answer);
        if self.op == Op::CreateBot
            && let Some(session) = answer["session_id"].as_i64()
        {
            // The bot exists by now, whether or not this can tell its ID.
            let bot: Result<i64, _> =
                sqlx::query_scalar("SELECT bot_id FROM croffle.sessions WHERE id = $1")
                    .bind(session)
                    .fetch_one(&pool)
                    .await;
            if let Ok(bot) = bot {
                answer["bot_id"] = bot.into();
            }
        }
        let mut device = json!({"ok": true});
        if !private.is_empty() {
            device["private"] = Value::Object(private);
        }
        let mut response = api::respond(StatusCode::OK, &device);
        for cookie in parts.headers.get_all(header::SET_COOKIE) {
            response
                .headers_mut()
                .append(header::SET_COOKIE, cookie.clone());
        }
        Ok((answer, response))
    }

    /// `values` when they are exactly the fields asked for, each with text.
    fn entered(&self, values: Value) -> Result<Map<String, Value>, Fault> {
        let entered = match values {
            Value::Object(entered) => entered,
            Value::Null => Map::new(),
            _ => return Err(Fault::Invalid),
        };
        let filled = |field: &&str| {
            entered
                .get(*field)
                .and_then(Value::as_str)
                .is_some_and(|text| !text.is_empty())
        };
        if entered.len() == self.fields.len() && self.fields.iter().all(filled) {
            Ok(entered)
        } else {
            Err(Fault::Invalid)
        }
    }

    /// The body for the route, with what the user entered in its place.
    async fn sent(
        &self,
        state: &AppState,
        headers: &HeaderMap,
        entered: Map<String, Value>,
    ) -> Result<Map<String, Value>, Fault> {
        let mut body = self.body.clone();
        body.remove("page");
        if self.op != Op::ChangeChannels {
            body.extend(entered);
            return Ok(body);
        }
        if self.verb() == "patch" {
            api::device(state, headers).await?;
            let patch = Patch::read(body.clone())?;
            let stored = registry::get(&state.pool, &patch.id).await?;
            // The save checks again, in the transaction that changes it.
            if stored.revision != patch.revision {
                return Err(Fault::Conflict);
            }
            let stored = serde_json::to_value(stored.config).map_err(|_| Fault::Unavailable)?;
            body.insert("op".to_owned(), "save".into());
            body.insert("config".to_owned(), patch.onto(stored));
        }
        if !entered.is_empty() {
            body.insert("secrets".to_owned(), Value::Object(entered));
        }
        Ok(body)
    }

    async fn call(
        &self,
        state: State<AppState>,
        request: Request,
        completion: Option<oneshot::Sender<bool>>,
    ) -> Response {
        let node = Ok(Path(self.id.unwrap_or_default()));
        let headers = |request: Request| request.into_parts().0.headers;
        match self.op {
            Op::Bots => api::bots(state, headers(request)).await,
            Op::Nodes => nodes::list(state, headers(request)).await,
            Op::Devices => api::devices(state, headers(request)).await,
            Op::Chats => chat::tree::get(state, headers(request)).await,
            Op::Ai => data::list(state, headers(request)).await,
            Op::Helper => data::get_helper(state, headers(request)).await,
            Op::Approvals => data::approvals(state, headers(request)).await,
            Op::Learning => data::learning(state, headers(request)).await,
            Op::Telemetry => telemetry::get(state, headers(request)).await,
            Op::Mcp => mcp::get(state, headers(request)).await,
            Op::McpOauth => mcp::oauth::get(state, request).await,
            Op::McpNode => nodes::mcp::catalog(state, node, headers(request)).await,
            Op::Integrations => integrations::api::get(state, request).await,
            Op::Channels => channels::api::get(state, request).await,
            Op::CreateBot => api::create_bot(state, request).await,
            Op::PairNode => api::pair_node(state, request).await,
            Op::NodeScopes => nodes::set_scopes(state, node, request).await,
            Op::NodeName => nodes::set_name(state, node, request).await,
            Op::RevokeDevice => api::revoke_device(state, node, request).await,
            Op::Chat => chat::tree::post(state, request).await,
            Op::History => api::chat_history(state, request).await,
            Op::CancelTurn => chat::cancel(state, request).await,
            Op::Schedules => schedule::handle(state, request).await,
            Op::AddAccount => data::create(state, request).await,
            Op::RenameAccount => data::rename(state, request).await,
            Op::RemoveAccount => data::remove(state, request).await,
            Op::Models => catalog::handle(state, request).await,
            Op::Login => login::handle(state, request).await,
            Op::SetAi => data::settings(state, request).await,
            Op::SetHelper => data::set_helper(state, request).await,
            Op::SetApprovals => data::set_approvals(state, request).await,
            Op::SetLearning => data::set_learning(state, request).await,
            Op::SetTelemetry => telemetry::set(state, request).await,
            Op::ChangeMcp => mcp::post(state, request).await,
            Op::ChangeMcpOauth => {
                mcp::oauth::post_with_completion(state, request, completion).await
            }
            Op::ChangeIntegrations => integrations::api::post(state, request).await,
            Op::ChangeChannels => channels::api::post(state, request).await,
            Op::ConnectedApps => connect::manage::handle(state, request).await,
            // Answered before anything is called.
            Op::Local => crate::http::fault(Fault::Invalid),
        }
    }

    /// What the body's selecting field says, empty without one.
    fn verb(&self) -> &str {
        self.op
            .verbs()
            .and_then(|(field, _)| self.body.get(field)?.as_str())
            .unwrap_or_default()
    }

    /// The answer of a read as an object, without what only the app shows.
    fn shown(&self, answer: Value) -> Map<String, Value> {
        let mut answer = match answer {
            Value::Object(answer) => answer,
            list => Map::from_iter([(self.name.to_owned(), list)]),
        };
        let hidden = match self.op {
            Op::Devices => Some("last_ip"),
            // `history` reads messages; here they would only fill pages.
            Op::Chats => Some("last_message"),
            _ => None,
        };
        if let Some(hidden) = hidden
            && let Some(Value::Array(entries)) = answer.get_mut(self.name)
        {
            for entry in entries.iter_mut().filter_map(Value::as_object_mut) {
                entry.remove(hidden);
            }
        }
        answer
    }

    /// What the model learns of a change the route confirmed with `answer`,
    /// and what only the user may see of it.
    fn receipt(&self, mut answer: Map<String, Value>) -> (Value, Map<String, Value>) {
        let mut private = Map::new();
        let id = |entry: Option<&Value>| entry.and_then(|entry| entry.get("id")).cloned();
        let mut receipt = json!({"ok": true});
        match (self.op, self.verb()) {
            (Op::PairNode | Op::Login, _)
            | (Op::ChangeMcpOauth | Op::ChangeIntegrations, "start") => {
                private.extend(PRIVATE.into_iter().filter_map(|name| {
                    let value = answer.remove(name)?;
                    (!value.is_null()).then(|| (name.to_owned(), value))
                }));
                if !private.is_empty() {
                    let names: Vec<_> = private.keys().cloned().collect();
                    answer.insert("shown_to_user".to_owned(), names.into());
                }
                return (Value::Object(answer), private);
            }
            // These answer the whole list; an added server is its last one.
            (Op::ChangeMcp, "add") => {
                let servers = answer.get("servers").and_then(Value::as_array);
                if let Some(id) = id(servers.and_then(|servers| servers.last())) {
                    receipt["id"] = id;
                }
            }
            (Op::ChangeMcp | Op::ConnectedApps, _) | (Op::ChangeChannels, "remove") => {}
            (Op::ChangeChannels, "save" | "patch") => {
                let changed = self.body.get("id").filter(|id| !id.is_null()).cloned();
                // Every change raises the revision by one. Read from the list
                // it could already be that of someone else's next change.
                let (id, revision) = match changed {
                    Some(id) => (
                        Some(id),
                        self.body
                            .get("revision")
                            .and_then(Value::as_i64)
                            .map_or(1, |revision| revision + 1),
                    ),
                    None => (id(self.added(&answer)), 1),
                };
                if let Some(id) = id {
                    receipt["id"] = id;
                    receipt["revision"] = revision.into();
                }
            }
            _ => return (Value::Object(answer), private),
        }
        (receipt, private)
    }

    /// The channel connection this request added, by its name, which only
    /// one connection of a provider has.
    fn added<'a>(&self, answer: &'a Map<String, Value>) -> Option<&'a Value> {
        let config = self.body.get("config")?;
        let name = config.get("name")?.as_str()?.trim();
        answer.get("connections")?.as_array()?.iter().find(|entry| {
            entry["config"]["provider"] == config["provider"]
                && entry["config"]["name"]
                    .as_str()
                    .is_some_and(|stored| settings::same_mcp_name(stored, name))
        })
    }
}

fn json_of(answer: impl Serialize) -> Result<Value, Fault> {
    serde_json::to_value(answer).map_err(|_| Fault::Unavailable)
}

/// `Invalid` when the field `name` or anything in it is, or looks like, a
/// secret.
fn clean(name: &str, value: &Value) -> Result<(), Fault> {
    let key: String = name
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if key == "code" || SECRET_KEYS.iter().any(|secret| key.ends_with(secret)) {
        return Err(Fault::Invalid);
    }
    guard::check(name)?;
    clean_value(value)
}

fn clean_value(value: &Value) -> Result<(), Fault> {
    match value {
        Value::String(text) => guard::check(text),
        Value::Array(entries) => entries.iter().try_for_each(clean_value),
        Value::Object(fields) => fields
            .iter()
            .try_for_each(|(name, value)| clean(name, value)),
        _ => Ok(()),
    }
}

/// The secrets the user enters for a request: those the operation cannot do
/// without, and with `replace` those of an existing channel connection.
fn fields(
    op: Op,
    verb: &str,
    body: &Map<String, Value>,
    replace: bool,
) -> Result<&'static [&'static str], Fault> {
    let added = body.get("id").is_none_or(Value::is_null);
    let fields: &[_] = match (op, verb) {
        (Op::Login, "submit") => &["code"],
        (Op::ChangeIntegrations, "add_profile" | "replace_key") => &["api_key"],
        (Op::ChangeChannels, "save") if added || replace => channel_fields(body)?,
        (Op::ChangeChannels, "patch") if replace => channel_fields(body)?,
        _ => &[],
    };
    Ok(fields)
}

/// A patch has to name the provider for this: nothing else in it tells the
/// user which secret is asked for.
fn channel_fields(body: &Map<String, Value>) -> Result<&'static [&'static str], Fault> {
    let provider = body.get("config").and_then(|config| config.get("provider"));
    match provider.and_then(Value::as_str) {
        Some("slack") => Ok(&["token", "app_token"]),
        Some("discord" | "incoming" | "outgoing") => Ok(&["token"]),
        _ => Err(Fault::Invalid),
    }
}

/// The request a handler gets: `body` with the headers the device sent its
/// approval with, which name it and the origin it uses.
fn request(
    mut headers: HeaderMap,
    client: ClientAddr,
    body: &Map<String, Value>,
) -> Result<Request, Fault> {
    let body = serde_json::to_vec(body).map_err(|_| Fault::Invalid)?;
    headers.remove(header::CONTENT_LENGTH);
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    // The model knows every scope, whatever the app shows.
    headers.insert(nodes::SCOPES_HEADER, node_wire::ALL.into());
    let mut request = Request::new(Body::from(body));
    *request.headers_mut() = headers;
    request.extensions_mut().insert(client);
    Ok(request)
}

/// The fault of a handler's answer, if it is one.
fn refused(status: StatusCode) -> Result<(), Fault> {
    if status.is_success() {
        return Ok(());
    }
    Err(match status {
        StatusCode::BAD_REQUEST | StatusCode::PAYLOAD_TOO_LARGE => Fault::Invalid,
        StatusCode::UNAUTHORIZED => Fault::Unauthorized,
        StatusCode::FORBIDDEN => Fault::Forbidden,
        StatusCode::TOO_MANY_REQUESTS => Fault::Limited,
        StatusCode::CONFLICT => Fault::Conflict,
        _ => Fault::Unavailable,
    })
}

/// The entries of the lists of `answer` from `page` on that fit in
/// [`MAX_DOC_ANSWER`], with everything else of it, and where it goes on.
fn paged(mut answer: Map<String, Value>, page: Page) -> Result<Value, Fault> {
    let mut names = Vec::new();
    let mut entries = Vec::new();
    for (name, value) in &mut answer {
        if let Value::Array(list) = value {
            entries.extend(std::mem::take(list).into_iter().map(|e| (names.len(), e)));
            names.push(name.clone());
        }
    }
    let total = entries.len();
    let mut room = MAX_DOC_ANSWER.saturating_sub(size(&answer) + PAGE_MARKS);
    for (index, (list, entry)) in entries.into_iter().enumerate().skip(page.offset) {
        let name = &names[list];
        let part = if index == page.offset { page.part } else { 0 };
        // With its comma.
        let bytes = size(&entry) + 1;
        if part == 0 && bytes <= room {
            room -= bytes;
            if let Some(Value::Array(kept)) = answer.get_mut(name) {
                kept.push(entry);
            }
            continue;
        }
        let mut next = Page {
            offset: index,
            part: 0,
        };
        // The first entry had the whole page and did not fit.
        if index == page.offset {
            let text = entry.to_string();
            let rest = text
                .get(part..)
                .filter(|rest| !rest.is_empty())
                .ok_or(Fault::Invalid)?;
            let piece = cut(rest, room.saturating_sub(PAGE_MARKS));
            if piece.len() < rest.len() {
                next.part = part + piece.len();
            } else {
                next.offset += 1;
            }
            answer.insert("partial".to_owned(), json!({"list": name, "json": piece}));
        }
        if next.offset < total {
            answer.insert("next_page".to_owned(), json!(next));
        }
        break;
    }
    Ok(Value::Object(answer))
}
