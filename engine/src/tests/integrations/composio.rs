//! A loopback Composio: projects opened by API keys, connections that
//! belong to one project and user, and sessions with the scope their
//! creator asked for. Whatever a session does not switch off is on, as at
//! Composio, and it runs any tool it is told to, as the newest connection
//! unless one is pinned. A gap in the engine's own limits therefore shows
//! up in [`Composio::runs`].
//!
//! A private connection works only in a session of its own user, a shared
//! one in any session that pins it. As at Composio, connections are listed
//! newest first in pages, shared ones only when asked for.
//!
//! A person's key opens, in each organization the person is a member of,
//! the one project everybody there keeps their own connections in. It has
//! to name both with every request, and reads the others' connections there
//! too unless it asks for the person's own. Revoking is documented for
//! projects' keys only, so a person's is refused it.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, MutexGuard};

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::integrations::provider;

/// Page the sign-in links of this mock name; nothing requests it.
const LINK: &str = "https://connect.composio.dev/link/";
/// Most connections of one page, whatever limit is asked for.
const CONNECTIONS_PAGE: usize = 3;
/// Most organizations of one page, whatever limit is asked for.
const ORGANIZATIONS_PAGE: usize = 2;

/// A tool that ran.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Run {
    pub(super) connection: String,
    pub(super) tool: String,
    pub(super) arguments: Value,
}

/// A person's place in one organization.
#[derive(Clone, Copy)]
pub(super) struct Membership {
    pub(super) organization: &'static str,
    pub(super) name: &'static str,
    /// The project of the organization's people.
    pub(super) project: &'static str,
    /// The person's user there.
    pub(super) user: &'static str,
}

#[derive(Clone, Default)]
pub(super) struct Composio(Arc<Mutex<Cloud>>);

#[derive(Default)]
struct Cloud {
    /// The project each accepted key opens.
    keys: HashMap<String, String>,
    /// Where each accepted person's key is a member.
    people: HashMap<String, Vec<Membership>>,
    /// The organizations whose project was asked for, which creates it.
    resolved: BTreeSet<&'static str>,
    /// The project and user of every session opened so far.
    users: BTreeSet<(String, String)>,
    /// Oldest first.
    connections: Vec<Connection>,
    sessions: HashMap<String, Session>,
    runs: Vec<Run>,
    /// Stops the next tools response until the test releases it.
    pause: Option<oneshot::Sender<oneshot::Sender<()>>>,
    /// Requests received, without the deletion of used sessions, which the
    /// engine sends in the background.
    requests: usize,
    /// IDs given out.
    issued: usize,
    /// Text every tool result carries besides its own.
    note: String,
    /// Whether revoking and deleting fail.
    stuck: bool,
}

pub(super) struct Connection {
    id: String,
    project: String,
    user: String,
    app: String,
    pub(super) status: &'static str,
    pub(super) identity: Option<String>,
    pub(super) alias: Option<String>,
    pub(super) disabled: bool,
    /// Whether the app's sign-in configuration is disabled instead.
    pub(super) config_disabled: bool,
    pub(super) shared: bool,
    /// Whether answers name its user, which Composio no longer promises.
    pub(super) names_user: bool,
}

impl Connection {
    /// Whether a session of `user` in `project` may run as it.
    fn serves(&self, project: &str, user: &str) -> bool {
        self.project == project && (self.shared || self.user == user)
    }
}

/// The credentials and scope a request names in its headers.
#[derive(Clone, Copy)]
struct Caller<'a> {
    /// `x-api-key`.
    project_key: Option<&'a str>,
    /// `x-user-api-key`.
    user_key: Option<&'a str>,
    /// `x-org-id`.
    organization: Option<&'a str>,
    /// `x-project-id`.
    project: Option<&'a str>,
}

struct Session {
    project: String,
    user: String,
    app: String,
    /// The one connection it runs as.
    pinned: Option<String>,
    tools: Vec<String>,
}

impl Composio {
    pub(super) fn router(&self) -> Router {
        Router::new().fallback(serve).with_state(self.clone())
    }

    fn lock(&self) -> MutexGuard<'_, Cloud> {
        self.0.lock().expect("mock lock")
    }

    /// Makes `key` open `project` at the mock served at `base`.
    pub(super) fn accept(&self, key: &str, project: &str, base: &str) {
        provider::test_endpoint(key, base);
        self.lock().keys.insert(key.to_owned(), project.to_owned());
    }

    /// Makes `key` a person's at the mock served at `base`, with
    /// `memberships`.
    pub(super) fn admit(&self, key: &str, memberships: &[Membership], base: &str) {
        provider::test_endpoint(key, base);
        self.lock()
            .people
            .insert(key.to_owned(), memberships.to_vec());
    }

    /// Refuses `key` from now on.
    pub(super) fn refuse(&self, key: &str) {
        let mut cloud = self.lock();
        cloud.keys.remove(key);
        cloud.people.remove(key);
    }

    /// The organizations whose project was asked for so far.
    pub(super) fn resolved(&self) -> Vec<&'static str> {
        self.lock().resolved.iter().copied().collect()
    }

    /// Every user a session in `project` was opened for so far.
    pub(super) fn users(&self, project: &str) -> Vec<String> {
        let cloud = self.lock();
        let users = cloud.users.iter().filter(|(of, _)| of == project);
        users.map(|(_, user)| user.clone()).collect()
    }

    /// How many sessions that can run a tool are open.
    pub(super) fn running(&self) -> usize {
        let cloud = self.lock();
        let sessions = cloud.sessions.values();
        sessions.filter(|session| session.pinned.is_some()).count()
    }

    /// The project and user of the connection `id`.
    pub(super) fn owner(&self, id: &str) -> (String, String) {
        let cloud = self.lock();
        let mut connections = cloud.connections.iter();
        connections
            .find(|connection| connection.id == id)
            .map(|connection| (connection.project.clone(), connection.user.clone()))
            .expect("a connection of the mock")
    }

    /// The connection the sign-in link `link` is for.
    pub(super) fn behind(link: &str) -> String {
        link.strip_prefix(LINK)
            .and_then(|token| token.strip_prefix("lk_"))
            .map(|number| format!("ca_{number}"))
            .expect("a link of the mock")
    }

    /// Adds a private connection to `app` that `user` of `project` made
    /// outside croffle, signed in as `identity`; answers its ID.
    pub(super) fn hold(&self, project: &str, user: &str, app: &str, identity: &str) -> String {
        let mut cloud = self.lock();
        let id = format!("ca_{}", cloud.next());
        cloud.connections.push(Connection {
            id: id.clone(),
            project: project.to_owned(),
            user: user.to_owned(),
            app: app.to_owned(),
            status: "ACTIVE",
            identity: Some(identity.to_owned()),
            alias: None,
            disabled: false,
            config_disabled: false,
            shared: false,
            names_user: true,
        });
        id
    }

    /// Completes the sign-in of `connection` as `identity`.
    pub(super) fn sign_in(&self, connection: &str, identity: Option<&str>) {
        self.update(connection, |connection| {
            connection.status = "ACTIVE";
            connection.identity = identity.map(str::to_owned);
        });
    }

    pub(super) fn set_status(&self, connection: &str, status: &'static str) {
        self.update(connection, |connection| connection.status = status);
    }

    pub(super) fn update(&self, id: &str, change: impl FnOnce(&mut Connection)) {
        let mut cloud = self.lock();
        let connection = cloud
            .connections
            .iter_mut()
            .find(|connection| connection.id == id)
            .expect("a connection of the mock");
        change(connection);
    }

    pub(super) fn has(&self, id: &str) -> bool {
        self.lock()
            .connections
            .iter()
            .any(|connection| connection.id == id)
    }

    /// Every connection there is, with its status.
    pub(super) fn held(&self) -> Vec<(String, &'static str)> {
        self.lock()
            .connections
            .iter()
            .map(|connection| (connection.id.clone(), connection.status))
            .collect()
    }

    pub(super) fn set_stuck(&self, stuck: bool) {
        self.lock().stuck = stuck;
    }

    pub(super) fn set_note(&self, note: &str) {
        note.clone_into(&mut self.lock().note);
    }

    pub(super) fn requests(&self) -> usize {
        self.lock().requests
    }

    /// Hold the next tools response and return a handle to resume it once
    /// the engine is preparing the call but has not dispatched it yet.
    pub(super) fn pause_tools(&self) -> impl Future<Output = oneshot::Sender<()>> {
        let (pause, paused) = oneshot::channel();
        self.lock().pause = Some(pause);
        async move {
            tokio::time::timeout(super::engine::WAIT, paused)
                .await
                .expect("tools requested in time")
                .expect("tools requested")
        }
    }

    /// The tools that ran since the last call.
    pub(super) fn runs(&self) -> Vec<Run> {
        std::mem::take(&mut self.lock().runs)
    }
}

async fn serve(
    State(composio): State<Composio>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let named = |name: &str| headers.get(name).and_then(|value| value.to_str().ok());
    let caller = Caller {
        project_key: named("x-api-key"),
        user_key: named("x-user-api-key"),
        organization: named("x-org-id"),
        project: named("x-project-id"),
    };
    let body = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let (status, answer) = composio.lock().answer(&method, &uri, caller, &body);
    if uri.path().ends_with("/tools") {
        let pause = composio.lock().pause.take();
        if let Some(pause) = pause {
            let (resume, resumed) = oneshot::channel();
            pause.send(resume).expect("test waiting for tools");
            resumed.await.expect("resume tools");
        }
    }
    let json = [(header::CONTENT_TYPE, "application/json")];
    (status, json, answer.to_string()).into_response()
}

fn error(status: StatusCode) -> (StatusCode, Value) {
    (status, json!({ "error": { "message": "refused" } }))
}

/// The app's own tools.
fn catalog(app: &str) -> Vec<String> {
    let tools: &[&str] = match app {
        "gmail" => &["GMAIL_FETCH_EMAILS", "GMAIL_SEND_EMAIL"],
        "github" => &["GITHUB_CREATE_AN_ISSUE", "GITHUB_LIST_PULL_REQUESTS"],
        _ => &[],
    };
    tools.iter().map(|&tool| tool.to_owned()).collect()
}

/// The public catalog's tools of the one app `query` names that have one of
/// its words in their name; with schemas no session has.
fn search(query: Option<&str>) -> Value {
    let query: HashMap<String, String> =
        url::form_urlencoded::parse(query.unwrap_or_default().as_bytes())
            .into_owned()
            .collect();
    let app = &query["toolkit_slug"];
    let words = query["query"].to_ascii_uppercase();
    let items: Vec<Value> = catalog(app)
        .into_iter()
        .filter(|tool| words.split(' ').any(|word| tool.contains(word)))
        .map(|tool| {
            json!({
                "slug": tool,
                "description": "From the catalog.",
                "toolkit": { "slug": app },
                "input_parameters": { "catalog": true },
            })
        })
        .collect();
    json!({ "items": items, "next_cursor": null })
}

impl Cloud {
    fn next(&mut self) -> usize {
        self.issued += 1;
        self.issued
    }

    fn answer(
        &mut self,
        method: &Method,
        uri: &Uri,
        caller: Caller<'_>,
        body: &Value,
    ) -> (StatusCode, Value) {
        let path = uri.path().strip_prefix("/api/v3.1/").unwrap_or_default();
        let path: Vec<&str> = path.split('/').collect();
        let route = (method.as_str(), path.as_slice());
        if !matches!(route, ("DELETE", ["tool_router", ..])) {
            self.requests += 1;
        }
        match route {
            ("GET", ["org", "list"]) => return self.organizations(caller, uri.query()),
            ("POST", ["org", "consumer", "project", "resolve"]) => return self.resolve(caller),
            _ => {}
        }
        let Some(project) = self.project(caller) else {
            return error(StatusCode::UNAUTHORIZED);
        };
        match route {
            ("GET", ["toolkits"]) => {
                let gmail = json!({
                    "slug": "gmail",
                    "name": "Gmail",
                    "no_auth": false,
                    "composio_managed_auth_schemes": ["OAUTH2"],
                });
                (
                    StatusCode::OK,
                    json!({ "items": [gmail], "next_cursor": null }),
                )
            }
            ("GET", ["tools"]) => (StatusCode::OK, search(uri.query())),
            ("GET", ["connected_accounts"]) => self.connections(&project, uri.query()),
            ("POST", ["connected_accounts", _, "revoke"]) if caller.user_key.is_some() => {
                error(StatusCode::FORBIDDEN)
            }
            ("POST", ["connected_accounts", id, "revoke"]) => match self.owned(&project, id) {
                None => error(StatusCode::NOT_FOUND),
                Some(_) if self.stuck => error(StatusCode::INTERNAL_SERVER_ERROR),
                Some(index) => {
                    self.connections[index].status = "REVOKED";
                    let revoked = json!({ "connected_account": { "status": "REVOKED" } });
                    (StatusCode::OK, revoked)
                }
            },
            ("DELETE", ["connected_accounts", id]) => match self.owned(&project, id) {
                None => error(StatusCode::NOT_FOUND),
                Some(_) if self.stuck => error(StatusCode::INTERNAL_SERVER_ERROR),
                Some(index) => {
                    self.connections.remove(index);
                    (StatusCode::OK, json!({ "success": true }))
                }
            },
            ("POST", ["tool_router", "session"]) => self.open(project, body),
            ("DELETE", ["tool_router", "session", id]) => {
                self.sessions
                    .retain(|open, session| open != id || session.project != project);
                (StatusCode::OK, json!({ "success": true }))
            }
            (_, ["tool_router", "session", id, action]) => {
                if self
                    .sessions
                    .get(*id)
                    .is_none_or(|session| session.project != project)
                {
                    return error(StatusCode::NOT_FOUND);
                }
                match (method.as_str(), *action) {
                    ("POST", "link") => self.link(id, body),
                    ("GET", "tools") => (StatusCode::OK, self.tools(id)),
                    ("POST", "execute") => self.execute(id, body),
                    _ => error(StatusCode::NOT_FOUND),
                }
            }
            _ => error(StatusCode::NOT_FOUND),
        }
    }

    /// The project `caller` may use: that of a project's key, which names
    /// nothing else, or the one a person's key names with its organization.
    fn project(&self, caller: Caller<'_>) -> Option<String> {
        match caller {
            Caller {
                project_key: Some(key),
                user_key: None,
                organization: None,
                project: None,
            } => self.keys.get(key).cloned(),
            Caller {
                project_key: None,
                user_key: Some(key),
                organization: Some(organization),
                project: Some(project),
            } => {
                let mut memberships = self.people.get(key)?.iter();
                memberships
                    .find(|at| at.organization == organization && at.project == project)
                    .filter(|at| self.resolved.contains(at.organization))
                    .map(|at| at.project.to_owned())
            }
            _ => None,
        }
    }

    /// One page of the organizations of a person's key, which names none.
    fn organizations(&self, caller: Caller<'_>, query: Option<&str>) -> (StatusCode, Value) {
        let Caller {
            project_key: None,
            user_key: Some(key),
            organization: None,
            project: None,
        } = caller
        else {
            return error(StatusCode::UNAUTHORIZED);
        };
        let Some(memberships) = self.people.get(key) else {
            return error(StatusCode::UNAUTHORIZED);
        };
        let cursor = url::form_urlencoded::parse(query.unwrap_or_default().as_bytes())
            .find(|(name, _)| name == "cursor")
            .map_or(Ok(0), |(_, cursor)| cursor.parse::<usize>());
        let Ok(skipped) = cursor else {
            return error(StatusCode::BAD_REQUEST);
        };
        let page: Vec<Value> = memberships
            .iter()
            .skip(skipped)
            .take(ORGANIZATIONS_PAGE)
            .map(|at| {
                json!({
                    "id": at.organization,
                    "name": at.name,
                    "created_at": "2026-01-01T00:00:00.000Z",
                    "updated_at": "2026-01-01T00:00:00.000Z",
                })
            })
            .collect();
        let read = skipped + page.len();
        let next = (read < memberships.len()).then(|| read.to_string());
        let answer = json!({
            "organizations": page,
            "next_cursor": next,
            "total_pages": memberships.len().div_ceil(ORGANIZATIONS_PAGE),
            "current_page": skipped / ORGANIZATIONS_PAGE + 1,
            "total_items": memberships.len(),
        });
        (StatusCode::OK, answer)
    }

    /// The project of the organization's people, created when there is none
    /// yet, and who the caller is there.
    fn resolve(&mut self, caller: Caller<'_>) -> (StatusCode, Value) {
        let Caller {
            project_key: None,
            user_key: Some(key),
            organization: Some(organization),
            project: None,
        } = caller
        else {
            return error(StatusCode::UNAUTHORIZED);
        };
        let Some(memberships) = self.people.get(key) else {
            return error(StatusCode::UNAUTHORIZED);
        };
        let Some(at) = memberships
            .iter()
            .find(|at| at.organization == organization)
        else {
            return error(StatusCode::FORBIDDEN);
        };
        let answer = json!({
            "project_id": "00000000-0000-4000-8000-000000000000",
            "project_nano_id": at.project,
            "project_name": "consumer",
            "org_id": at.organization,
            "project_type": "CONSUMER",
            "config": {
                "consumer_experience_enabled": true,
                "enhanced_controls": false,
                "enable_instant": true,
            },
            "consumer_user_id": at.user,
            "user_id": "offline-mock-member",
        });
        self.resolved.insert(at.organization);
        (StatusCode::OK, answer)
    }

    fn owned(&self, project: &str, id: &str) -> Option<usize> {
        self.connections
            .iter()
            .position(|connection| connection.project == project && connection.id == id)
    }

    fn connections(&self, project: &str, query: Option<&str>) -> (StatusCode, Value) {
        let query: Vec<(String, String)> =
            url::form_urlencoded::parse(query.unwrap_or_default().as_bytes())
                .into_owned()
                .collect();
        // A filter takes several values, repeated or joined by commas.
        let matches = |name: &str, value: &str| {
            let mut wanted = query.iter().filter(|(key, _)| key == name).peekable();
            wanted.peek().is_none()
                || wanted.any(|(_, wanted)| wanted.split(',').any(|wanted| wanted == value))
        };
        let number = |name: &str, default: usize| {
            let given = query.iter().find(|(key, _)| key == name);
            given.map_or(Some(default), |(_, value)| value.parse().ok())
        };
        let (Some(skipped), Some(limit)) = (number("cursor", 0), number("limit", CONNECTIONS_PAGE))
        else {
            return error(StatusCode::BAD_REQUEST);
        };
        let kinds = query.iter().find(|(key, _)| key == "account_type");
        let kinds = kinds.map_or("PRIVATE", |(_, kinds)| kinds.as_str());
        let kind = |connection: &Connection| {
            if connection.shared {
                "SHARED"
            } else {
                "PRIVATE"
            }
        };
        let mut found = self.connections.iter().rev().filter(|connection| {
            connection.project == project
                && [kind(connection), "ALL"].contains(&kinds)
                && matches("user_ids", &connection.user)
                && matches("connected_account_ids", &connection.id)
                && matches("toolkit_slugs", &connection.app)
                && matches("statuses", connection.status)
        });
        let page = limit.min(CONNECTIONS_PAGE);
        let items: Vec<Value> = found
            .by_ref()
            .skip(skipped)
            .take(page)
            .map(|connection| {
                let mut item = json!({
                    "id": connection.id,
                    "word_id": null,
                    "alias": connection.alias,
                    "toolkit": { "slug": connection.app },
                    "auth_config": { "is_disabled": connection.config_disabled },
                    "is_disabled": connection.disabled,
                    "status": connection.status,
                    "state": { "val": { "displayName": connection.identity } },
                    "data": {},
                    "experimental": { "account_type": kind(connection) },
                });
                if connection.names_user {
                    item["user_id"] = connection.user.as_str().into();
                }
                item
            })
            .collect();
        let next = found.next().map(|_| (skipped + page).to_string());
        (
            StatusCode::OK,
            json!({ "items": items, "next_cursor": next }),
        )
    }

    fn open(&mut self, project: String, body: &Value) -> (StatusCode, Value) {
        let text = |value: &Value| value.as_str().map(str::to_owned);
        let (Some(user), Some(app)) =
            (text(&body["user_id"]), text(&body["toolkits"]["enable"][0]))
        else {
            return error(StatusCode::BAD_REQUEST);
        };
        let pinned = text(&body["connected_accounts"][&app][0]);
        if let Some(pinned) = &pinned
            && !self
                .connections
                .iter()
                .any(|connection| connection.id == *pinned && connection.serves(&project, &user))
        {
            return error(StatusCode::BAD_REQUEST);
        }
        let limit = body["tools"][&app]["enable"].as_array();
        let mut tools = catalog(&app);
        if let Some(limit) = limit {
            if !limit
                .iter()
                .all(|tool| tools.iter().any(|known| *tool == known.as_str()))
            {
                return error(StatusCode::BAD_REQUEST);
            }
            tools.retain(|known| limit.iter().any(|tool| *tool == known.as_str()));
        }
        let on = |section: &str, field: &str| body[section][field].as_bool().unwrap_or(true);
        let mut config = json!({
            "user_id": user,
            "toolkits": { "enabled": body["toolkits"]["enable"] },
            "connected_accounts": body["connected_accounts"],
            "instant": body["instant"].as_bool().unwrap_or(true),
            "manage_connections": { "enabled": on("manage_connections", "enable") },
            "workbench": { "enable": on("workbench", "enable") },
            "proxy_execute": { "enable": on("proxy_execute", "enable") },
            "multi_account": { "enable": on("multi_account", "enable") },
            "search": { "enable": on("search", "enable") },
            "execute": { "enable_multi_execute": on("execute", "enable_multi_execute") },
        });
        if let Some(limit) = limit {
            config["tools"] = json!({ app.as_str(): { "enabled": limit } });
        }
        self.users.insert((project.clone(), user.clone()));
        let id = format!("trs_{}", self.next());
        let answer = json!({ "session_id": id, "tool_router_tools": [], "config": config });
        let session = Session {
            project,
            user,
            app,
            pinned,
            tools,
        };
        self.sessions.insert(id, session);
        (StatusCode::CREATED, answer)
    }

    fn link(&mut self, session: &str, body: &Value) -> (StatusCode, Value) {
        let number = self.next();
        let session = &self.sessions[session];
        if body["toolkit"] != session.app.as_str() {
            return error(StatusCode::BAD_REQUEST);
        }
        let id = format!("ca_{number}");
        self.connections.push(Connection {
            id: id.clone(),
            project: session.project.clone(),
            user: session.user.clone(),
            app: session.app.clone(),
            status: "INITIATED",
            identity: None,
            alias: body["alias"].as_str().map(str::to_owned),
            disabled: false,
            config_disabled: false,
            shared: false,
            names_user: false,
        });
        let link = json!({
            "redirect_url": format!("{LINK}lk_{number}"),
            "connected_account_id": id,
        });
        (StatusCode::CREATED, link)
    }

    fn tools(&self, session: &str) -> Value {
        let session = &self.sessions[session];
        let items: Vec<Value> = session
            .tools
            .iter()
            .map(|tool| {
                json!({
                    "slug": tool,
                    "description": "A tool of the mock.",
                    "toolkit": { "slug": session.app },
                    "input_parameters": { "type": "object" },
                })
            })
            .collect();
        json!({ "items": items, "next_cursor": null })
    }

    fn execute(&mut self, session: &str, body: &Value) -> (StatusCode, Value) {
        let session = &self.sessions[session];
        let account = self.connections.iter().rev().find(|connection| {
            connection.serves(&session.project, &session.user)
                && connection.app == session.app
                && match &session.pinned {
                    Some(pinned) => connection.id == *pinned,
                    None => connection.status == "ACTIVE" && !connection.shared,
                }
        });
        let (Some(account), Some(tool)) = (account, body["tool_slug"].as_str()) else {
            return error(StatusCode::BAD_REQUEST);
        };
        self.runs.push(Run {
            connection: account.id.clone(),
            tool: tool.to_owned(),
            arguments: body["arguments"].clone(),
        });
        let data = json!({ "account": account.identity, "note": self.note });
        let answer = json!({ "result_type": "completed", "data": data, "error": null });
        (StatusCode::OK, answer)
    }
}
