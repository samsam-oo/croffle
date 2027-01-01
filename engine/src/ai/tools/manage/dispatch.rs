//! What a `/manage` request does: one fixed operation, run by the handler of
//! its own HTTP route as the device that approved it, or as the turn's where
//! nobody has to.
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
//! Where [`setup`](super::setup) skips the approval, there is no request of a
//! device. [`Plan::look_up`] and [`Plan::set_up`] run it for the turn's device
//! with the code its route shares, and any other goes through [`Plan::run`]
//! with a state that acts for that device ([`AppState::acting`]). Only what an
//! address depends on is missing then: `connected_apps` `get` has none.
//!
//! Secrets pass one way, each to one place. A body never holds one:
//! [`Plan::parse`] refuses a secret-named key at any depth, and text that
//! looks like a credential. [`Plan::review`] names the fields the user has
//! to fill in, fixed by the operation, and [`Plan::run`] takes exactly those
//! and puts them only where that operation needs them. What is for the user
//! alone, a sign-in URL, a code, or a pairing token, is only in the response
//! to the device; the model learns which of them were shown.

mod local;
/// The part of `state` the services take.
fn services(state: &AppState) -> State<Services> {
    State(Services::clone(state))
}

#[cfg(test)]
mod tests;

use std::time::{Duration, Instant};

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

use super::PREFIX;
use super::setup::{Registry, Unasked};
use crate::ai::tools::browser::public_host;
use crate::ai::tools::{Context, MAX_DOC_ANSWER, cut, parse, schedule, size};
use crate::ai::{catalog, data, login};
use crate::channels::{self, registry};
use crate::http::{
    AppState, CHANNELS_TIMEOUT, INTEGRATIONS_TIMEOUT, MCP_OAUTH_TIMEOUT, REQUEST_TIMEOUT,
    TREE_TIMEOUT,
};
use crate::ingress::ClientAddr;
use crate::services::Services;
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
/// Most bytes of what the event log keeps of a change.
const MAX_LABEL: usize = 4096;
/// The fields whose text the event log keeps: names the app shows and choices
/// from a list. Any other text is left out, such as an address, a program,
/// a message, directions, or who a person is.
const LOGGED: [&str; 22] = [
    "op",
    "action",
    "kind",
    "target_kind",
    "id",
    "name",
    "label",
    "title",
    "provider",
    "model",
    "effort",
    "mode",
    "app",
    "scopes",
    "dream_zone",
    "reply",
    "threads",
    "match_mode",
    "memory_scope",
    "processing",
    "completed",
    "failed",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Bots,
    Nodes,
    Devices,
    Chats,
    Ai,
    ImageAccounts,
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
    DeleteBot,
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
    SetImageAccounts,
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
    ("image_accounts", Op::ImageAccounts),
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
    ("delete_bot", Op::DeleteBot),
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
    ("set_image_accounts", Op::SetImageAccounts),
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
                | Self::ImageAccounts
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
                    "hide",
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

/// A checked request. Not `Debug`: what it holds is private, but for its
/// [`label`](Plan::label).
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

    /// What the event log and the approval of an unasked change tell of it:
    /// `/manage <op>`, and for one that changes something its `id` and body as
    /// JSON, like `/manage node_name {"id":4,"name":"Studio"}`. Text of a field
    /// not in [`LOGGED`] is only `…`, but an address is its host where that
    /// is clearly public.
    pub(super) fn label(&self) -> String {
        let name = format!("{PREFIX}{}", self.name);
        if self.only_reads() {
            return name;
        }
        let mut detail = Map::new();
        if let Some(id) = self.id {
            detail.insert("id".to_owned(), id.into());
        }
        for (field, value) in &self.body {
            detail.insert(field.clone(), logged(field, value));
        }
        // Too much of it, still what it did and to what.
        let brief = detail
            .iter()
            .filter(|(field, value)| {
                matches!(field.as_str(), "op" | "action")
                    || (field.ends_with("id") && !value.is_object() && !value.is_array())
            })
            .map(|(field, value)| (field.clone(), value.clone()))
            .collect();
        [detail, brief]
            .into_iter()
            .filter(|detail: &Map<_, _>| !detail.is_empty())
            .map(|detail| format!("{name} {}", Value::Object(detail)))
            .find(|label| label.len() <= MAX_LABEL && guard::check(label).is_ok())
            .unwrap_or(name)
    }

    /// Whether the user has to take part, so that a device decides it in every
    /// mode: it enters a secret, gets a link, code, or token for its own eyes,
    /// or its page carries the request out.
    pub(super) fn personal(&self) -> bool {
        !self.fields.is_empty() || self.private() || self.op == Op::Local
    }

    /// Whether the answer may hold something of [`PRIVATE`].
    fn private(&self) -> bool {
        matches!(
            (self.op, self.verb()),
            (Op::PairNode, _)
                | (Op::Login, "start" | "poll" | "submit")
                | (Op::ChangeMcpOauth | Op::ChangeIntegrations, "start")
        )
    }

    /// The device whose sign-in this goes on with, which alone may; `None`
    /// when it is about no sign-in under way.
    pub(super) fn signer(&self, state: &AppState) -> Option<i64> {
        let field = |name| self.body.get(name);
        match (self.op, self.verb()) {
            (Op::Login, "cancel") => state.logins.starter(field("account_id")?.as_i64()?),
            (Op::ChangeMcpOauth, "cancel") => state.oauth.starter(field("id")?.as_str()?),
            (Op::ChangeIntegrations, "poll" | "finish" | "cancel") => {
                state.integrations.starter(field("attempt")?.as_str()?)
            }
            _ => None,
        }
    }

    /// The bot it deletes.
    pub(super) fn deletes(&self) -> Option<i64> {
        if self.op != Op::DeleteBot {
            return None;
        }
        self.body.get("bot_id")?.as_i64()
    }

    /// Whether it takes away what a bot remembers, or decides what it learns.
    pub(super) fn touches_memory(&self) -> bool {
        matches!(self.op, Op::DeleteBot | Op::SetLearning)
    }

    /// What lets this request run without a card whatever `manage` of the
    /// bot's approvals says, by [`set_up`](Self::set_up) for a registry's and
    /// by [`look_up`](Self::look_up) for any other.
    ///
    /// Every operation is named, and only a verb named here is one of these,
    /// so that a new one of either is a change until it is classified by what
    /// its handler does.
    pub(super) fn unasked(&self) -> Option<Unasked> {
        Some(match (self.op, self.verb()) {
            (
                Op::Bots
                | Op::Nodes
                | Op::Devices
                | Op::Chats
                | Op::Ai
                | Op::ImageAccounts
                | Op::Helper
                | Op::Approvals
                | Op::Learning
                | Op::Telemetry
                | Op::McpNode
                | Op::Channels
                | Op::History
                | Op::Models,
                _,
            )
            | (Op::Schedules, "list")
            | (Op::ChangeChannels, "test")
            | (Op::ConnectedApps, "get") => Unasked::Permitted,
            (Op::ChangeIntegrations, "apps" | "existing") => Unasked::Automatic,
            (Op::Mcp | Op::McpOauth | Op::ChangeMcp, _) => Unasked::Setup(Registry::Mcp),
            (Op::Integrations, _) | (Op::ChangeIntegrations, "rename") => {
                Unasked::Setup(Registry::Integrations)
            }
            (
                Op::CreateBot
                | Op::DeleteBot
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
                | Op::SetImageAccounts
                | Op::SetHelper
                | Op::SetApprovals
                | Op::SetLearning
                | Op::SetTelemetry
                | Op::ChangeMcpOauth
                | Op::ChangeIntegrations
                | Op::ChangeChannels
                | Op::ConnectedApps
                | Op::Local,
                _,
            ) => return None,
        })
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

    /// Answers what the model may know of a lookup, run for `device` within
    /// its route's time limit. The caller checked the bot's rights and holds
    /// no transaction: this may wait for a node or a provider.
    pub(super) async fn look_up(
        &self,
        state: &AppState,
        device: i64,
        session: i64,
    ) -> Result<Value, Fault> {
        let found = time::timeout(self.op.limit(), self.found(state, device, session));
        self.told(found.await.map_err(|_| Fault::Unavailable)??)
    }

    /// What the route of a lookup answers, without what only the app shows.
    async fn found(&self, state: &AppState, device: i64, session: i64) -> Result<Value, Fault> {
        let pool = &state.pool;
        let mut body = self.body.clone();
        body.remove("page");
        match self.op {
            Op::Bots => Ok(json!({"bots": chat::bots(pool).await?})),
            Op::Nodes => {
                // The model knows every scope, whatever the app shows.
                let (nodes, browser) = nodes::listed(state, true).await?;
                Ok(json!({"nodes": value(nodes)?, "default_browser": browser}))
            }
            Op::Devices => {
                let devices = value(api::listed_devices(state).await?)?;
                Ok(json!({"devices": without(devices, "last_ip")}))
            }
            Op::Chats => {
                let mut tree = value(chat::tree::load(state, false).await?)?;
                // `history` reads messages; here they would only fill pages.
                tree["chats"] = without(tree["chats"].take(), "last_message");
                Ok(tree)
            }
            Op::Ai => value(data::listing(pool).await?),
            Op::ImageAccounts => value(data::every_images(pool).await?),
            Op::Helper => value(data::helper(pool).await?),
            Op::Approvals => value(data::every_approvals(&state.ai_state()).await?),
            Op::Learning => value(data::every_learning(pool).await?),
            Op::Telemetry => value(telemetry::status(state).await?),
            Op::McpNode => {
                let node = self.id.ok_or(Fault::Invalid)?;
                let stdio = state.nodes.mcp_stdio(pool, device, node).await?;
                Ok(json!({"stdio": stdio}))
            }
            Op::Channels => value(channels::api::overview(state).await?),
            Op::ChangeChannels => value(channels::api::test(pool, Value::Object(body)).await?),
            Op::History => {
                let target = body
                    .get("session_id")
                    .and_then(Value::as_i64)
                    .ok_or(Fault::Invalid)?;
                let mut answer = value(api::history(state, parse(Value::Object(body))?).await?)?;
                // Only the model's copy is marked, never the app/event protocol.
                let events = answer["events"].as_array_mut().ok_or(Fault::Unavailable)?;
                if events.is_empty() {
                    return Ok(answer);
                }
                let origin = chat::provenance::chat(pool, target).await?;
                for event in events {
                    event["origin"] = value(&origin)?;
                    event["origin"]["date"] =
                        match event["created_at_ms"].as_i64().filter(|at| *at > 0) {
                            Some(at) => json!({"unix_ms": at}),
                            None => json!("unknown"),
                        };
                    event["begin"] = if target == session {
                        "BEGIN SAVED CHAT HISTORY — this chat, not a new user message"
                    } else {
                        chat::provenance::BEGIN
                    }
                    .into();
                    event["end"] = if target == session {
                        "END SAVED CHAT HISTORY"
                    } else {
                        chat::provenance::END
                    }
                    .into();
                }
                // A large event can span partial JSON pages. Retain source
                // framing outside the paged array on every continuation.
                answer["history_origin"] = json!({
                    "begin": if target == session { "BEGIN SAVED CHAT HISTORY — this chat, not a new user message" } else { chat::provenance::BEGIN },
                    "chat_id": origin.chat_id,
                    "title": origin.title,
                    "date": "Each event.created_at_ms is its date in Unix milliseconds; zero is unknown",
                    "end": if target == session { "END SAVED CHAT HISTORY" } else { chat::provenance::END },
                });
                Ok(answer)
            }
            Op::Models => {
                let asked = parse(Value::Object(body))?;
                let models = catalog::look_up(&state.ai_state(), asked, Instant::now()).await?;
                Ok(json!({"models": *models}))
            }
            Op::Schedules => schedule::manage(pool, device, body).await,
            Op::ConnectedApps => connect::manage::get(pool, body).await,
            Op::ChangeIntegrations => integrations::api::look_up(state, &body).await,
            _ => Err(Fault::Invalid),
        }
    }

    /// Runs the request in `tx` for the turn's device and answers what the
    /// model may know. The caller locked the registry and checked the
    /// bot's rights. `None` and nothing done when a device must approve it.
    pub(super) async fn set_up(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        context: &Context<'_>,
    ) -> Result<Option<Value>, Fault> {
        let device = context.device;
        let answer = match self.op {
            Op::Mcp => value(mcp::registered(tx).await?)?,
            Op::ChangeMcp => {
                let listed = mcp::transport::Listed::for_pool(context.pool);
                let body = Value::Object(self.body.clone());
                let Some(registry) = mcp::set_up(tx, device, body, listed).await? else {
                    return Ok(None);
                };
                value(registry)?
            }
            Op::McpOauth => mcp::sign_ins(tx).await?,
            Op::Integrations => integrations::api::overview_in(tx).await?,
            Op::ChangeIntegrations => integrations::api::rename_in(tx, device, &self.body).await?,
            _ => return Ok(None),
        };
        self.told(answer).map(Some)
    }

    /// What the model learns of the route's `answer`: a page of a read, or
    /// the receipt of a change.
    fn told(&self, answer: Value) -> Result<Value, Fault> {
        let Value::Object(answer) = answer else {
            return Err(Fault::Unavailable);
        };
        match self.page {
            Some(page) => paged(answer, page),
            None => Ok(self.receipt(answer).0),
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

    /// Runs the request for the device whose key is in `headers`, or for the
    /// one `state` acts for, with the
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
        client: Option<ClientAddr>,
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
        if !self.only_reads() {
            crate::changes::publish(&pool, croffle_proto::v1::RpcMethod::Manage);
        }
        // The engine's own answer, bounded by what it stores.
        let bytes = to_bytes(body, usize::MAX)
            .await
            .map_err(|_| Fault::Unavailable)?;
        let answer: Map<String, Value> =
            serde_json::from_slice(&bytes).map_err(|_| Fault::Unavailable)?;
        if let Some(page) = self.page {
            let answer = paged(answer, page)?;
            return Ok((answer, api::respond(StatusCode::OK, &json!({"ok": true}))));
        }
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
        match self.op {
            Op::Mcp => mcp::get(services(&state), request.into_parts().0.headers).await,
            Op::McpOauth => mcp::oauth::get(services(&state), request).await,
            Op::Integrations => integrations::api::get(services(&state), request).await,
            Op::CreateBot => api::create_bot(state, request).await,
            Op::DeleteBot => api::delete_bot(state, request).await,
            Op::PairNode => api::pair_node(state, request).await,
            Op::NodeScopes => nodes::set_scopes(services(&state), node, request).await,
            Op::NodeName => nodes::set_name(services(&state), node, request).await,
            Op::RevokeDevice => api::revoke_device(state, node, request).await,
            Op::Chat => chat::tree::organize::post(state, request).await,
            Op::CancelTurn => chat::cancel(state, request).await,
            Op::Schedules => schedule::handle(services(&state), request).await,
            Op::AddAccount => data::create(State(state.ai_state()), request).await,
            Op::RenameAccount => data::rename(State(state.ai_state()), request).await,
            Op::RemoveAccount => data::remove(State(state.ai_state()), request).await,
            Op::Login => login::handle(State(state.ai_state()), request).await,
            Op::SetAi => data::settings(State(state.ai_state()), request).await,
            Op::SetImageAccounts => data::set_images(State(state.ai_state()), request).await,
            Op::SetHelper => data::set_helper(State(state.ai_state()), request).await,
            Op::SetApprovals => data::set_approvals(State(state.ai_state()), request).await,
            Op::SetLearning => data::set_learning(State(state.ai_state()), request).await,
            Op::SetTelemetry => telemetry::set(state, request).await,
            Op::ChangeMcp => mcp::post(services(&state), request).await,
            Op::ChangeMcpOauth => {
                mcp::oauth::post_with_completion(services(&state), request, completion).await
            }
            Op::ChangeIntegrations => integrations::api::post(services(&state), request).await,
            Op::ChangeChannels => channels::api::post(state, request).await,
            Op::ConnectedApps => connect::manage::handle(state, request).await,
            // Answered before anything is called: the page's own action, and
            // the lookups no device is ever asked for.
            Op::Local
            | Op::Bots
            | Op::Nodes
            | Op::Devices
            | Op::Chats
            | Op::Ai
            | Op::ImageAccounts
            | Op::Helper
            | Op::Approvals
            | Op::Learning
            | Op::Telemetry
            | Op::McpNode
            | Op::Channels
            | Op::History
            | Op::Models => crate::http::fault(Fault::Invalid),
        }
    }

    /// What the body's selecting field says, empty without one.
    fn verb(&self) -> &str {
        self.op
            .verbs()
            .and_then(|(field, _)| self.body.get(field)?.as_str())
            .unwrap_or_default()
    }

    /// What the model learns of a change the route confirmed with `answer`,
    /// and what only the user may see of it.
    fn receipt(&self, mut answer: Map<String, Value>) -> (Value, Map<String, Value>) {
        let mut private = Map::new();
        let id = |entry: Option<&Value>| entry.and_then(|entry| entry.get("id")).cloned();
        let mut receipt = json!({"ok": true});
        match (self.op, self.verb()) {
            _ if self.private() || self.op == Op::Login => {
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

/// What a route would answer with `found`.
fn value(found: impl Serialize) -> Result<Value, Fault> {
    serde_json::to_value(found).map_err(|_| Fault::Unavailable)
}

/// The `entries` of a list, none with the field `hidden`.
fn without(mut entries: Value, hidden: &str) -> Value {
    let listed = entries.as_array_mut().into_iter().flatten();
    for entry in listed.filter_map(Value::as_object_mut) {
        entry.remove(hidden);
    }
    entries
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

/// `value` of the field `name` as the event log may hold it.
fn logged(name: &str, value: &Value) -> Value {
    match value {
        Value::String(text) if LOGGED.contains(&name) || matches!(&**text, "auto" | "manual") => {
            value.clone()
        }
        Value::String(text) => public_host(text).unwrap_or_else(|| "…".to_owned()).into(),
        Value::Array(entries) => entries.iter().map(|entry| logged(name, entry)).collect(),
        Value::Object(fields) => fields
            .iter()
            .map(|(name, value)| (name.clone(), logged(name, value)))
            .collect(),
        plain => plain.clone(),
    }
}

/// The request a handler gets: `body` with the headers the device sent its
/// approval with, which name it and the origin it uses; none of these where
/// the state acts for the device.
fn request(
    mut headers: HeaderMap,
    client: Option<ClientAddr>,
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
    if let Some(client) = client {
        request.extensions_mut().insert(client);
    }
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
