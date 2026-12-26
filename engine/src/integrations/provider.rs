//! The Composio adapter: every request the engine makes to it, for one
//! profile: one project key and one opaque `user_id` of ours, or one User
//! API key and the Composio For You user it belongs to ([`personal`]).
//!
//! Written to Composio's public REST v3.1 description
//! (<https://backend.composio.dev/api/v3.1/openapi.json>, read on
//! 2026-12-22). [`wire`] holds the host, bounds, and status mapping.
//!
//! **Linking.** [`Client::start`] opens a session that allows several
//! accounts of one app, only to obtain a Connect Link. It never runs a
//! tool. Whether Composio keeps a link usable after its session is deleted
//! is undocumented, so that session is left in place.
//!
//! **Connections** are read through the list endpoint filtered by our
//! `user_id`, since Composio no longer promises that field in answers.
//!
//! **Reuse.** The project also holds connections other users made.
//! [`Client::existing`] lists all of them for the user to pick from, those
//! that cannot be used with the reason. The list grants nothing:
//! [`Client::import`] checks the picked one again. A private one is used as
//! its owner, whom only a list filtered by that owner proves. A
//! shared one is used as our `user_id`, pinned like any other; that its
//! access rules allow this shows only in opening a session with it, so
//! [`Client::import`] does. Who owns a connection never goes into an answer
//! for a device or an agent.
//!
//! **For You.** The consumer project of an organization holds connections
//! of all its members, and a User API key reaches further still. So such a
//! profile has only the connections of its own user: every request names
//! the organization and project, every list is filtered by that user, a
//! connection of anyone else is left out or refused, and no other user can
//! be entered. Sign-ins started here belong to that user too.
//!
//! **App slugs** are lower-case here. Composio's answers may spell them in
//! any ASCII case.
//!
//! **Running.** [`Client::tools`], [`Client::search`], and
//! [`Client::prepare`] each open a session of their own: one toolkit,
//! exactly one connected account, and everything that could reach further
//! switched off ([`closed`]). The configuration Composio echoes must say the
//! same ([`Session::open`]), and only tools of that toolkit may be listed. A
//! prepared call's session exposes exactly the one tool. Sessions never
//! expire at Composio, so each is deleted when dropped.
//!
//! **Finding tools.** [`Client::search`] asks Composio's public catalog for
//! the app's tools that match a few plain words, and only for their slugs.
//! What it answers are the tools a session of the account, limited to those
//! slugs, offers: the catalog alone makes no tool known, and the session's
//! own search stays off.
//!
//! Faults besides those of [`wire`]: `Invalid` for malformed input, an
//! unknown or meta tool, or a connection that this profile does not have;
//! `Conflict` from `tools`, `search`, and `prepare` when the connection is
//! not usable and has to be reconnected, and from `import` when it is not
//! usable or no longer what the user picked; `Forbidden` when an answer is
//! wider than what was asked for.

mod personal;
mod wire;

#[cfg(test)]
mod tests;

use std::borrow::Cow;
use std::time::Duration;

use reqwest::StatusCode;
use reqwest::header::HeaderMap;
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use url::Url;
use zeroize::Zeroizing;

pub(crate) use self::personal::Enrollment;
use self::personal::Scope;
use self::wire::Wire;
use crate::integrations::{
    Account, COMPOSIO, COMPOSIO_PERSONAL, CONNECTED, Profile, RECONNECT, Target,
};
use crate::{Fault, guard};

/// Shortest and longest key accepted.
const KEY_BYTES: std::ops::RangeInclusive<usize> = 8..=512;
/// Longest ID or tool slug accepted.
const MAX_ID: usize = 128;
/// Longest app slug accepted.
const MAX_APP: usize = 64;
/// Longest search text accepted.
const MAX_SEARCH: usize = 128;
/// Longest page cursor accepted.
const MAX_CURSOR: usize = 1024;
/// Longest app name shown; longer ones are cut.
const MAX_NAME: usize = 64;
/// Longest identity accepted; a longer one is treated as unknown, since a
/// cut one could equal another account's.
const MAX_IDENTITY: usize = 256;
/// Longest user ID of a connection's owner accepted, in bytes.
const MAX_USER: usize = 256;
/// Path of the list of connections.
const CONNECTIONS: &str = "/connected_accounts";
/// Connections asked for per page. Each may carry several long tokens, and
/// a page over the body limit of [`wire`] could not be read at all.
const CONNECTIONS_PAGE: &str = "20";
/// [`Candidate::reason`] of a connection that is unusable for any other
/// cause, or not understood.
const UNAVAILABLE: &str = "unavailable";
/// Apps asked for per page.
const APPS_PAGE: &str = "100";
/// Pages read before answering one without any app that can be connected.
const MAX_APP_PAGES: usize = 5;
/// Tools per page. Schemas are long, and one answer to the agent holds
/// about this many.
const TOOLS_PAGE: &str = "20";
/// Most tools of the catalog one search looks at, one page of a session.
const MAX_FOUND: usize = 20;
/// Longest tool query accepted, in bytes.
const MAX_QUERY: usize = 256;
/// Most words of a tool query sent to the catalog.
const MAX_WORDS: usize = 8;
/// Time for one tool call, as for MCP servers.
const CALL_TIMEOUT: Duration = Duration::from_secs(300);
/// Most accounts of one app Composio lets a linking session allow.
const MAX_LINKED: u8 = 10;
/// Stands for an ID of a [`Scope`] in a tool's answer.
const PRIVATE: &str = "[withheld]";
/// Hosts of a Connect Link.
const LINK_HOSTS: [&str; 2] = ["connect.composio.dev", "app.composio.dev"];

/// One profile's access to Composio. The key is never logged or answered.
pub(crate) struct Client {
    /// The user at Composio whose connections these are: the profile's, or
    /// the one of `scope`.
    user: String,
    profile: String,
    generation: String,
    base: Cow<'static, str>,
    key: Zeroizing<String>,
    headers: HeaderMap,
    /// Where `key` is used, for a User API key only.
    scope: Option<Scope>,
}

/// One page of apps the user can connect.
#[derive(Serialize)]
pub(crate) struct Apps {
    pub apps: Vec<App>,
    pub next_cursor: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct App {
    pub slug: String,
    pub name: String,
}

/// A started sign-in. Whoever opens `url` decides which app account is
/// connected: show it only to the device that asked, never store or log it.
pub(crate) struct Link {
    pub url: String,
    pub connection_id: String,
}

/// What Composio says about one connection of this profile.
pub(crate) struct Connection {
    /// `pending`, `connected`, `failed`, or `reconnect`.
    pub status: String,
    /// The app account's name at the app, once connected.
    pub identity: Option<String>,
    /// Whether `identity` names one app account and no other, so that an
    /// equal one proves the same account. Elsewhere it may be a mere
    /// display name.
    pub verified: bool,
}

/// One page of the connections a profile may pick from.
#[derive(Serialize)]
pub(crate) struct Existing {
    /// May be empty although there is a next page.
    pub accounts: Vec<Candidate>,
    pub next_cursor: Option<String>,
}

/// A connection made elsewhere. Serializes to what a device may see of it.
#[derive(Serialize)]
pub(crate) struct Candidate {
    /// Composio's ID of the connection.
    pub id: String,
    pub app: String,
    /// The app account's name at the app; not verified.
    pub identity: Option<String>,
    /// The name it has at Composio.
    pub alias: Option<String>,
    /// Whether Composio does not say who owns it, so that the user must.
    pub needs_user_id: bool,
    /// Why it cannot be imported: `disabled`, `expired`, `pending`,
    /// `failed`, or `unavailable`. `None` when [`Client::import`] may
    /// accept it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<&'static str>,
}

/// One tool of one account, ready to run once. Nothing has run yet; dropped
/// unused, its session is deleted.
pub(crate) struct Prepared {
    session: Session,
    name: String,
}

#[derive(Deserialize)]
struct Page<T> {
    items: Vec<T>,
    #[serde(default)]
    next_cursor: Option<String>,
}

#[derive(Deserialize)]
struct Slug {
    slug: String,
}

#[derive(Deserialize)]
struct Toolkit {
    slug: String,
    name: String,
    #[serde(default)]
    no_auth: bool,
    #[serde(default)]
    composio_managed_auth_schemes: Vec<IgnoredAny>,
}

#[derive(Deserialize)]
struct Remote {
    id: String,
    toolkit: Slug,
    auth_config: AuthConfig,
    is_disabled: bool,
    status: String,
    user_id: Option<String>,
    experimental: Option<Sharing>,
    state: Option<State>,
}

#[derive(Deserialize)]
struct Id {
    id: String,
}

#[derive(Deserialize)]
struct Sharing {
    account_type: String,
}

#[derive(Deserialize)]
struct AuthConfig {
    is_disabled: bool,
}

#[derive(Deserialize)]
struct State {
    val: Option<Named>,
}

#[derive(Deserialize)]
struct Named {
    #[serde(rename = "displayName")]
    display_name: Option<String>,
}

impl Remote {
    /// `pending`, `connected`, `failed`, or `reconnect`.
    fn status(&self) -> Result<&'static str, Fault> {
        match self.status.as_str() {
            "INITIALIZING" | "INITIATED" => Ok("pending"),
            "FAILED" => Ok("failed"),
            "ACTIVE" if !self.is_disabled && !self.auth_config.is_disabled => Ok(CONNECTED),
            "ACTIVE" | "EXPIRED" | "INACTIVE" | "REVOKED" => Ok(RECONNECT),
            _ => Err(Fault::Unavailable),
        }
    }

    /// [`Candidate::reason`] as far as its state decides it.
    fn reason(&self) -> Option<&'static str> {
        if self.is_disabled || self.auth_config.is_disabled {
            return Some("disabled");
        }
        match self.status.as_str() {
            "ACTIVE" => None,
            "EXPIRED" => Some("expired"),
            "INITIALIZING" | "INITIATED" => Some("pending"),
            "FAILED" => Some("failed"),
            _ => Some(UNAVAILABLE),
        }
    }

    /// Whether users other than its owner may be allowed to use it.
    /// Composio's default is that they are not.
    fn shared(&self) -> Result<bool, Fault> {
        match &self.experimental {
            None => Ok(false),
            Some(sharing) => match sharing.account_type.as_str() {
                "PRIVATE" => Ok(false),
                "SHARED" => Ok(true),
                _ => Err(Fault::Unavailable),
            },
        }
    }

    fn display_name(&self) -> Option<&str> {
        self.state.as_ref()?.val.as_ref()?.display_name.as_deref()
    }
}

#[derive(Deserialize)]
struct Tool {
    slug: String,
    #[serde(default)]
    description: String,
    toolkit: Slug,
    input_parameters: Map<String, Value>,
}

impl Tool {
    /// It as MCP lists it.
    fn listed(self) -> Value {
        json!({
            "name": self.slug,
            "description": self.description,
            "inputSchema": self.input_parameters,
        })
    }
}

/// A tool of the catalog, by what it is looked up by: nothing else of it is
/// used.
#[derive(Deserialize)]
struct Found {
    slug: String,
    toolkit: Slug,
}

#[derive(Deserialize)]
struct Opened {
    session_id: String,
}

/// `Ok` for the slug, ID, or name `text`: safe in a URL path.
fn checked(text: &str) -> Result<&str, Fault> {
    let valid = !text.is_empty()
        && text.len() <= MAX_ID
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'));
    if valid { Ok(text) } else { Err(Fault::Invalid) }
}

/// `Ok` for what can be a key of any kind.
fn checked_key(key: &str) -> Result<&str, Fault> {
    let valid = KEY_BYTES.contains(&key.len())
        && key
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && !matches!(byte, b'"' | b'\\'));
    if valid { Ok(key) } else { Err(Fault::Invalid) }
}

/// `Ok` for the ID of a connection's owner, any text its project chose,
/// such as an email address or `auth0|…`: one value of a list filter, and
/// no credential, least of all `key`.
fn checked_user<'a>(user: &'a str, key: &str) -> Result<&'a str, Fault> {
    let valid = !user.is_empty()
        && user.len() <= MAX_USER
        && user.trim() == user
        && !user
            .chars()
            .any(|c| c.is_control() || matches!(c, ',' | '[' | ']' | '"' | '\\'))
        && !user.contains(key)
        && guard::check(user).is_ok();
    if valid { Ok(user) } else { Err(Fault::Invalid) }
}

/// An app that may be connected: a lower-case slug that is not one of
/// Composio's own toolkits.
fn checked_app(app: &str) -> Result<&str, Fault> {
    if app.len() > MAX_APP
        || app.bytes().any(|byte| byte.is_ascii_uppercase())
        || app.starts_with(COMPOSIO)
    {
        return Err(Fault::Invalid);
    }
    checked(app)
}

/// Whether `tool` is one of Composio's own (`COMPOSIO_…`), not an app's.
fn meta(tool: &str) -> bool {
    tool.get(..COMPOSIO.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(COMPOSIO))
}

/// The words of a tool `query` that may leave for the catalog: the first
/// [`MAX_WORDS`] made of letters, also joined by `_` or `-`. So no address,
/// link, number, or ID goes along. `Invalid` when none is left.
fn keywords(query: &str) -> Result<String, Fault> {
    if query.len() > MAX_QUERY {
        return Err(Fault::Invalid);
    }
    let words: Vec<&str> = query
        .split_whitespace()
        .map(|word| word.trim_matches(['.', ',', ';', ':', '!', '?', '"', '\'', '(', ')']))
        .filter(|word| {
            word.contains(char::is_alphabetic)
                && word
                    .chars()
                    .all(|c| c.is_alphabetic() || matches!(c, '_' | '-'))
        })
        .take(MAX_WORDS)
        .collect();
    if words.is_empty() {
        return Err(Fault::Invalid);
    }
    Ok(words.join(" "))
}

fn checked_cursor(cursor: &str) -> Result<&str, Fault> {
    let valid = !cursor.is_empty()
        && cursor.len() <= MAX_CURSOR
        && cursor.bytes().all(|byte| byte.is_ascii_graphic());
    if valid {
        Ok(cursor)
    } else {
        Err(Fault::Invalid)
    }
}

impl Client {
    /// `stored` is the vault's plaintext: a project key, or what
    /// [`Self::enroll`] or [`Self::rotate`] made of a User API key.
    /// `Invalid` when the profile is of another kind. Nothing is contacted.
    pub(crate) fn new(profile: &Profile, stored: Zeroizing<String>) -> Result<Self, Fault> {
        let (key, scope) = match profile.provider.as_str() {
            COMPOSIO if !stored.starts_with(personal::PREFIX) => {
                checked_key(&stored)?;
                (stored, None)
            }
            COMPOSIO_PERSONAL => {
                let (key, scope) = personal::open(&stored)?;
                (key, Some(scope))
            }
            _ => return Err(Fault::Invalid),
        };
        let headers = match &scope {
            Some(scope) => scope.headers(&key)?,
            None => wire::headers(&[("x-api-key", key.as_str())])?,
        };
        let user = scope.as_ref().map_or(&profile.user_id, |scope| &scope.user);
        Ok(Self {
            user: user.clone(),
            profile: profile.id.clone(),
            generation: profile.generation.clone(),
            base: base(&key),
            key,
            headers,
            scope,
        })
    }

    /// Finds out whose connections the User API key `key`, as entered, is
    /// for, in the organization `org_id` when the user picked one. May
    /// create the organization's consumer project. `Invalid` when the
    /// profile is of another kind, or the key or `org_id` is not one of the
    /// user's.
    pub(crate) async fn enroll(
        profile: &Profile,
        key: Zeroizing<String>,
        org_id: Option<&str>,
    ) -> Result<Enrollment, Fault> {
        if profile.provider != COMPOSIO_PERSONAL {
            return Err(Fault::Invalid);
        }
        let key = personal::raw(&key)?;
        personal::enroll(base(key), key, org_id).await
    }

    /// What to store for the User API key `key`, as entered, in place of
    /// this client's. `Conflict` unless it is for the same user in the same
    /// organization and project; `Invalid` for a key of another kind.
    pub(crate) async fn rotate(&self, key: Zeroizing<String>) -> Result<Zeroizing<String>, Fault> {
        let current = self.scope.as_ref().ok_or(Fault::Invalid)?;
        let key = personal::raw(&key)?;
        personal::rotate(base(key), key, current).await
    }

    async fn wire(&self) -> Result<Wire, Fault> {
        Wire::open(self.base.clone(), self.headers.clone()).await
    }

    /// `Ok` when Composio accepts the key for reading connections.
    pub(crate) async fn check(&self) -> Result<(), Fault> {
        let query = [("user_ids", self.user.as_str()), ("limit", "1")];
        self.wire()
            .await?
            .get(CONNECTIONS, &query)
            .await?
            .json::<Page<IgnoredAny>>(Fault::Unavailable)
            .map(drop)
    }

    /// Apps matching `search` that the user can sign in to without setting
    /// up an OAuth app first, most used first.
    pub(crate) async fn apps(&self, search: &str, cursor: Option<&str>) -> Result<Apps, Fault> {
        let search = search.trim();
        if search.len() > MAX_SEARCH || search.chars().any(char::is_control) {
            return Err(Fault::Invalid);
        }
        let mut cursor = cursor
            .map(|cursor| checked_cursor(cursor).map(str::to_owned))
            .transpose()?;
        let wire = self.wire().await?;
        let mut apps = Vec::new();
        for _ in 0..MAX_APP_PAGES {
            let mut query = vec![
                ("type", "native"),
                ("sort_by", "usage"),
                ("limit", APPS_PAGE),
            ];
            if !search.is_empty() {
                query.push(("search", search));
            }
            if let Some(cursor) = &cursor {
                query.push(("cursor", cursor));
            }
            let page: Page<Toolkit> = wire.get("/toolkits", &query).await?.json(Fault::Invalid)?;
            apps.extend(page.items.into_iter().filter_map(app));
            cursor = next(page.next_cursor)?;
            if !apps.is_empty() || cursor.is_none() {
                break;
            }
        }
        Ok(Apps {
            apps,
            next_cursor: cursor,
        })
    }

    /// Starts one more sign-in to `app`; existing connections stay as they
    /// are.
    pub(crate) async fn start(&self, app: &str) -> Result<Link, Fault> {
        #[derive(Deserialize)]
        struct Started {
            redirect_url: String,
            connected_account_id: String,
        }

        let app = checked_app(app)?;
        let mut random = [0u8; 16];
        getrandom::fill(&mut random).map_err(|_| Fault::Unavailable)?;
        let mut config = closed(&self.user, app);
        config["multi_account"] = json!({
            "enable": true,
            "max_accounts_per_toolkit": MAX_LINKED,
            "require_explicit_selection": true,
        });
        let wire = self.wire().await?;
        let opened: Opened = wire
            .post("/tool_router/session", &config)
            .await?
            .json(Fault::Invalid)?;
        let id = checked(&opened.session_id).map_err(|_| Fault::Unavailable)?;
        let alias = format!("croffle-{}", hex::encode(random));
        let started: Started = wire
            .post(
                &format!("/tool_router/session/{id}/link"),
                &json!({ "toolkit": app, "alias": alias }),
            )
            .await?
            .json(Fault::Invalid)?;
        checked(&started.connected_account_id).map_err(|_| Fault::Unavailable)?;
        if !connect_link(&started.redirect_url) {
            return Err(Fault::Forbidden);
        }
        Ok(Link {
            url: started.redirect_url,
            connection_id: started.connected_account_id,
        })
    }

    /// The connection `connection_id` to `app`. `Invalid` when this key and
    /// `user_id` do not have it, so `Ok` also proves the project.
    pub(crate) async fn inspect(
        &self,
        app: &str,
        connection_id: &str,
    ) -> Result<Connection, Fault> {
        self.connection(&self.wire().await?, app, connection_id)
            .await
    }

    /// The connection of `account`, as [`Self::inspect`] for one signed in
    /// to here; an imported one as the user it was imported for.
    pub(crate) async fn inspect_account(&self, account: &Account) -> Result<Connection, Fault> {
        self.reached(&self.wire().await?, account).await
    }

    async fn reached(&self, wire: &Wire, account: &Account) -> Result<Connection, Fault> {
        let (app, id) = (&account.app, &account.connection_id);
        let user = match &account.import_user_id {
            Some(user) if self.scope.is_none() => user,
            Some(user) if *user != self.user => return Err(Fault::Forbidden),
            _ => return self.connection(wire, app, id).await,
        };
        // Our user is the owner of a private connection but only a guest of
        // a shared one, which a list filtered by it leaves out.
        if *user == self.user {
            let remote = lookup(wire, app, id, None).await?;
            if remote.shared()? {
                return self.describe(&remote);
            }
        }
        self.describe(&lookup(wire, app, id, Some(user)).await?)
    }

    async fn connection(&self, wire: &Wire, app: &str, id: &str) -> Result<Connection, Fault> {
        if self.scope.is_some() {
            // Its owner may have shared it at Composio since.
            return self.describe(&lookup(wire, app, id, Some(&self.user)).await?);
        }
        let query = [
            ("connected_account_ids", checked(id)?),
            ("user_ids", self.user.as_str()),
        ];
        let remote = only(wire, &query, checked_app(app)?, id, Some(&self.user)).await?;
        self.describe(&remote)
    }

    fn describe(&self, remote: &Remote) -> Result<Connection, Fault> {
        let status = remote.status()?;
        let identity = remote
            .display_name()
            .filter(|_| status == CONNECTED)
            .and_then(|name| self.shown(name));
        Ok(Connection {
            status: status.to_owned(),
            verified: identity.is_some_and(|identity| unique(&remote.toolkit.slug, identity)),
            identity: identity.map(str::to_owned),
        })
    }

    /// `name` when it can be shown: an [`identity`] that reveals nothing.
    fn shown<'a>(&self, name: &'a str) -> Option<&'a str> {
        identity(name).filter(|name| !self.reveals(name))
    }

    /// Whether `text` contains the key or an ID of its scope.
    fn reveals(&self, text: &str) -> bool {
        text.contains(self.key.as_str())
            || self
                .scope
                .as_ref()
                .is_some_and(|scope| scope.ids().iter().any(|id| text.contains(id)))
    }

    /// One page of all the project's connections, whichever user made them,
    /// or for a User API key all of its own user's; whether shared or not,
    /// and whatever their status. Of these, only those whose ID or app slug
    /// is malformed are left out.
    pub(crate) async fn existing(&self, cursor: Option<&str>) -> Result<Existing, Fault> {
        let mut query = vec![("account_type", "ALL"), ("limit", CONNECTIONS_PAGE)];
        if self.scope.is_some() {
            query.push(("user_ids", &self.user));
        }
        if let Some(cursor) = cursor {
            query.push(("cursor", checked_cursor(cursor)?));
        }
        let wire = self.wire().await?;
        // Read one by one, so that an unexpected one does not hide the rest.
        let page: Page<Value> = wire.get(CONNECTIONS, &query).await?.json(Fault::Invalid)?;
        let next_cursor = next(page.next_cursor)?;
        let mut accounts: Vec<Candidate> = page
            .items
            .iter()
            .filter_map(|item| self.candidate(item))
            .collect();
        self.recognize(&wire, &mut accounts).await;
        Ok(Existing {
            accounts,
            next_cursor,
        })
    }

    /// The listed connection `item` as shown to the user. `None` when its ID
    /// or app slug is malformed, or it is not this [`Scope`]'s.
    fn candidate(&self, item: &Value) -> Option<Candidate> {
        let owner = &item["user_id"];
        if self.scope.is_some() && !owner.is_null() && *owner != self.user {
            return None;
        }
        let id = checked(item["id"].as_str()?).ok()?;
        let app = checked(item["toolkit"]["slug"].as_str()?)
            .ok()?
            .to_ascii_lowercase();
        let importable = match (checked_app(&app), Remote::deserialize(item)) {
            (Ok(_), Ok(remote)) => self.importable(&remote),
            _ => Err(UNAVAILABLE),
        };
        let shown = |name: &Value| {
            name.as_str()
                .and_then(|name| self.shown(name))
                .map(str::to_owned)
        };
        Some(Candidate {
            id: id.to_owned(),
            identity: shown(&item["state"]["val"]["displayName"]),
            alias: shown(&item["alias"]).or_else(|| shown(&item["word_id"])),
            needs_user_id: importable == Ok(true),
            reason: importable.err(),
            app,
        })
    }

    /// Whether importing `remote` takes the ID of its owner, or the
    /// [`Candidate::reason`] why it cannot be imported.
    fn importable(&self, remote: &Remote) -> Result<bool, &'static str> {
        if let Some(reason) = remote.reason() {
            return Err(reason);
        }
        if remote.shared().map_err(|_| UNAVAILABLE)? {
            return Ok(false);
        }
        match &remote.user_id {
            Some(owner) => checked_user(owner, &self.key)
                .map(|_| false)
                .map_err(|_| UNAVAILABLE),
            None => Ok(self.scope.is_none()),
        }
    }

    /// Clears `needs_user_id` for connections of our own user, whose ID the
    /// user was never shown and could not enter. It only spares a question,
    /// so when Composio does not answer it, the accounts stay as they are.
    async fn recognize(&self, wire: &Wire, accounts: &mut [Candidate]) {
        let unknown: Vec<&str> = accounts
            .iter()
            .filter(|account| account.needs_user_id)
            .map(|account| account.id.as_str())
            .collect();
        if unknown.is_empty() {
            return;
        }
        // Composio's own client sends several values as one, comma-joined.
        let unknown = unknown.join(",");
        let query = [
            ("connected_account_ids", unknown.as_str()),
            ("user_ids", self.user.as_str()),
            ("limit", CONNECTIONS_PAGE),
        ];
        let own = wire
            .get(CONNECTIONS, &query)
            .await
            .and_then(|reply| reply.json::<Page<Id>>(Fault::Invalid));
        let Ok(own) = own else {
            return;
        };
        for account in accounts {
            if own.items.iter().any(|own| own.id == account.id) {
                account.needs_user_id = false;
            }
        }
    }

    /// Checks again that the connection `id` to `app` is usable and still
    /// `identity`'s, as [`Self::existing`] showed it, and answers it with
    /// the user to use it as. `user_id` is the owner the user entered for a
    /// private connection, never accepted with a User API key. `Invalid`
    /// when the project has no such connection or its owner is another or
    /// unknown.
    pub(crate) async fn import(
        &self,
        app: &str,
        id: &str,
        identity: Option<&str>,
        user_id: Option<&str>,
    ) -> Result<(Connection, String), Fault> {
        let entered = user_id
            .map(|user| checked_user(user.trim(), &self.key))
            .transpose()?;
        if self.scope.is_some() && entered.is_some() {
            return Err(Fault::Invalid);
        }
        let wire = self.wire().await?;
        let owner = self.scope.as_ref().map(|scope| scope.user.as_str());
        let mut remote = lookup(&wire, app, id, owner).await?;
        let shared = remote.shared()?;
        let user = if shared || owner.is_some() {
            if entered.is_some() {
                return Err(Fault::Invalid);
            }
            self.user.clone()
        } else {
            let user = match entered.or(remote.user_id.as_deref()) {
                Some(owner) => checked_user(owner, &self.key)?.to_owned(),
                None => self.user.clone(),
            };
            remote = lookup(&wire, app, id, Some(&user)).await?;
            user
        };
        let connection = self.describe(&remote)?;
        if connection.status != CONNECTED
            || connection.identity.as_deref() != identity
            || remote.shared()? != shared
        {
            return Err(Fault::Conflict);
        }
        if shared {
            // The key just read the connection, so a refusal is about it.
            Session::open(wire, &user, app, id, None, Fault::Conflict)
                .await
                .map_err(|fault| match fault {
                    Fault::Unauthorized => Fault::Conflict,
                    fault => fault,
                })?;
        }
        Ok((connection, user))
    }

    /// Asks Composio to revoke the connection at the app and then to delete
    /// it: (revoked, deleted). An app without revocation, or a connection
    /// that has nothing left to revoke, is deleted without it. When the
    /// revocation merely failed, the connection is kept so that a retry can
    /// still revoke it. A connection that is already gone counts as deleted.
    ///
    /// Composio documents revoking for project keys only. Where it refuses a
    /// User API key, no retry would help, so the connection is deleted.
    pub(crate) async fn disconnect(&self, connection_id: &str) -> Result<(bool, bool), Fault> {
        #[derive(Deserialize)]
        struct Revoked {
            connected_account: Status,
        }
        #[derive(Deserialize)]
        struct Status {
            status: String,
        }

        let path = format!("/connected_accounts/{}", checked(connection_id)?);
        let wire = self.wire().await?;
        let reply = match wire.post(&format!("{path}/revoke"), &json!({})).await {
            Ok(reply) => reply,
            Err(Fault::Unavailable) => return Ok((false, false)),
            Err(Fault::Unauthorized) if self.scope.is_some() => {
                return match delete(&wire, &path).await {
                    Err(Fault::Unauthorized) => Err(Fault::Unauthorized),
                    deleted => Ok((false, deleted.is_ok())),
                };
            }
            Err(fault) => return Err(fault),
        };
        let revoked = match reply.status {
            StatusCode::NOT_FOUND => return Ok((false, true)),
            StatusCode::BAD_REQUEST | StatusCode::CONFLICT => false,
            _ => match reply.json::<Revoked>(Fault::Unavailable) {
                Ok(answer) if answer.connected_account.status == "REVOKED" => true,
                _ => return Ok((false, false)),
            },
        };
        Ok((revoked, delete(&wire, &path).await.is_ok()))
    }

    /// Deletes the connection of an abandoned sign-in at Composio without
    /// revoking anything at the app, where another connection may share the
    /// grant. `Ok` when it is already gone.
    pub(crate) async fn discard(&self, connection_id: &str) -> Result<(), Fault> {
        let path = format!("/connected_accounts/{}", checked(connection_id)?);
        delete(&self.wire().await?, &path).await
    }

    /// One page of the account's tools as an MCP `tools/list` result.
    pub(crate) async fn tools(
        &self,
        target: &Target,
        cursor: Option<&str>,
    ) -> Result<Value, Fault> {
        let cursor = cursor.map(checked_cursor).transpose()?;
        let session = self.session(target, None).await?;
        let page = session.tools(cursor).await?;
        let next = next(page.next_cursor)?;
        let tools: Vec<Value> = page.items.into_iter().map(Tool::listed).collect();
        let mut result = json!({ "tools": tools });
        if let Some(next) = next {
            result["nextCursor"] = next.into();
        }
        self.withhold(&mut result);
        Ok(result)
    }

    /// The account's tools that Composio's catalog finds for `query`, at
    /// most [`MAX_FOUND`] in its order, as one MCP `tools/list` result;
    /// `truncated` when it found more. Only the [`keywords`] of `query` are
    /// sent; `Invalid`, with nothing sent, when it has none or carries a
    /// credential or an ID of the scope. `Unavailable` also when Composio
    /// refuses the search, which says nothing about the account.
    pub(crate) async fn search(&self, target: &Target, query: &str) -> Result<Value, Fault> {
        guard::check(query)?;
        if self.reveals(query) {
            return Err(Fault::Invalid);
        }
        let words = keywords(query)?;
        let wire = self.connected(target).await?;
        let Account {
            app, connection_id, ..
        } = &target.account;
        let user = self.user_of(&target.account);
        let limit = MAX_FOUND.to_string();
        let filter = [
            ("toolkit_slug", app.as_str()),
            ("query", words.as_str()),
            ("include_deprecated", "false"),
            // Else tools of the project's custom apps could be missing.
            ("user_id", user),
            ("limit", limit.as_str()),
        ];
        let page: Page<Found> = wire
            .get("/tools", &filter)
            .await
            .map_err(|fault| match fault {
                // The key just read the connection: it may lack only this.
                Fault::Unauthorized => Fault::Unavailable,
                fault => fault,
            })?
            .json(Fault::Unavailable)?;
        let mut slugs: Vec<String> = Vec::new();
        for Found { slug, toolkit } in page.items {
            if !toolkit.slug.eq_ignore_ascii_case(app) || meta(&slug) {
                return Err(Fault::Forbidden);
            }
            // One with another kind of slug could not be called either.
            if checked(&slug).is_ok() && !slugs.contains(&slug) {
                slugs.push(slug);
            }
        }
        let mut truncated = slugs.len() > MAX_FOUND || next(page.next_cursor)?.is_some();
        slugs.truncate(MAX_FOUND);
        let mut tools = Vec::new();
        if !slugs.is_empty() {
            let session = Session::open(
                wire,
                user,
                app,
                connection_id,
                Some(&slugs),
                Fault::Unavailable,
            )
            .await?;
            let offered = session.tools(None).await?;
            truncated |= next(offered.next_cursor)?.is_some();
            for tool in offered.items {
                let place = slugs.iter().position(|slug| *slug == tool.slug);
                tools.push((place.ok_or(Fault::Forbidden)?, tool));
            }
            tools.sort_by_key(|(place, _)| *place);
        }
        let tools: Vec<Value> = tools.into_iter().map(|(_, tool)| tool.listed()).collect();
        let mut result = json!({ "tools": tools, "nextCursor": null });
        if truncated {
            result["truncated"] = true.into();
        }
        self.withhold(&mut result);
        Ok(result)
    }

    /// Opens a session for one call of the tool `name` with the account.
    /// `Invalid` when the app has no such tool. Nothing runs yet.
    pub(crate) async fn prepare(&self, target: &Target, name: &str) -> Result<Prepared, Fault> {
        let name = checked(name)?.to_owned();
        if meta(&name) {
            return Err(Fault::Invalid);
        }
        let only = std::slice::from_ref(&name);
        let session = self.session(target, Some(only)).await?;
        let page = session.tools(None).await?;
        match page.items.as_slice() {
            [] => Err(Fault::Invalid),
            [tool] if tool.slug == name && page.next_cursor.is_none() => {
                Ok(Prepared { session, name })
            }
            _ => Err(Fault::Forbidden),
        }
    }

    /// Runs `prepared` once with `arguments` (an object) and answers an MCP
    /// `tools/call` result. After `Unavailable` it may have run. A request
    /// for further input is a failed call, never answered for the user.
    pub(crate) async fn execute(
        &self,
        prepared: Prepared,
        arguments: Value,
    ) -> Result<Value, Fault> {
        if !arguments.is_object() {
            return Err(Fault::Invalid);
        }
        let Prepared { session, name } = prepared;
        let answer: Value = session
            .wire
            .post_within(
                &format!("/tool_router/session/{}/execute", session.id),
                &json!({
                    "tool_slug": name,
                    "arguments": arguments,
                    "enable_auto_workbench_offload": false,
                }),
                CALL_TIMEOUT,
            )
            .await?
            .json(Fault::Invalid)?;
        let mut result = outcome(&answer)?;
        self.withhold(&mut result);
        Ok(result)
    }

    /// A session for `target`'s account alone, after checking that its
    /// connection is usable; for all its tools, or only the distinct `tools`.
    async fn session(&self, target: &Target, tools: Option<&[String]>) -> Result<Session, Fault> {
        let wire = self.connected(target).await?;
        // Composio names an unknown tool as a bad request.
        let refused = tools.map_or(Fault::Unavailable, |_| Fault::Invalid);
        Session::open(
            wire,
            self.user_of(&target.account),
            &target.account.app,
            &target.account.connection_id,
            tools,
            refused,
        )
        .await
    }

    /// The user at Composio that `account` is used as.
    fn user_of<'a>(&'a self, account: &'a Account) -> &'a str {
        account.import_user_id.as_deref().unwrap_or(&self.user)
    }

    /// The wire to use `target` with, after checking that it is this
    /// client's and its connection usable.
    async fn connected(&self, target: &Target) -> Result<Wire, Fault> {
        let Target { profile, account } = target;
        if profile.id != self.profile
            || profile.generation != self.generation
            || account.profile_id != self.profile
        {
            return Err(Fault::Forbidden);
        }
        let wire = self.wire().await?;
        match self.reached(&wire, account).await {
            Ok(connection) if connection.status == CONNECTED => {}
            Ok(_) | Err(Fault::Invalid) => return Err(Fault::Conflict),
            Err(fault) => return Err(fault),
        }
        Ok(wire)
    }

    /// Replaces every string of `value` that contains the key, and every
    /// object with a field name that [`Self::reveals`] something, whole;
    /// within other strings, only the IDs of the scope.
    fn withhold(&self, value: &mut Value) {
        match value {
            Value::String(text) => {
                if text.contains(self.key.as_str()) {
                    guard::WITHHELD.clone_into(text);
                    return;
                }
                for id in self.scope.iter().flat_map(Scope::ids) {
                    if text.contains(id) {
                        *text = text.replace(id, PRIVATE);
                    }
                }
            }
            Value::Array(items) => items.iter_mut().for_each(|item| self.withhold(item)),
            Value::Object(fields) => {
                if fields.keys().any(|name| self.reveals(name)) {
                    *value = guard::WITHHELD.into();
                } else {
                    fields.values_mut().for_each(|field| self.withhold(field));
                }
            }
            Value::Null | Value::Bool(_) | Value::Number(_) => {}
        }
    }
}

/// An execution session at Composio, deleted from a spawned task when
/// dropped.
struct Session {
    wire: Wire,
    id: String,
    app: String,
}

impl Session {
    /// Opens a session pinned to `connection` of `app`, and to the distinct
    /// `tools` if given, and checks that Composio's echoed configuration
    /// says so. `refused` when Composio refuses to open it.
    async fn open(
        wire: Wire,
        user: &str,
        app: &str,
        connection: &str,
        tools: Option<&[String]>,
        refused: Fault,
    ) -> Result<Self, Fault> {
        let mut config = closed(user, app);
        config["multi_account"] = json!({ "enable": false });
        config["connected_accounts"] = json!({ app: [connection] });
        config["preload"] = json!({ "tools": "all" });
        if let Some(tools) = tools {
            config["tools"] = json!({ app: { "enable": tools } });
        }
        let answer: Value = wire
            .post("/tool_router/session", &config)
            .await?
            .json(refused)?;
        let id = answer["session_id"].as_str().ok_or(Fault::Unavailable)?;
        let session = Self {
            wire,
            id: checked(id).map_err(|_| Fault::Unavailable)?.to_owned(),
            app: app.to_owned(),
        };
        if pinned(&answer, user, app, connection, tools) {
            Ok(session)
        } else {
            Err(Fault::Forbidden)
        }
    }

    /// One page of the session's tools, all of them the app's own.
    async fn tools(&self, cursor: Option<&str>) -> Result<Page<Tool>, Fault> {
        let mut query = vec![("limit", TOOLS_PAGE)];
        if let Some(cursor) = cursor {
            query.push(("cursor", cursor));
        }
        let path = format!("/tool_router/session/{}/tools", self.id);
        let page: Page<Tool> = self.wire.get(&path, &query).await?.json(Fault::Invalid)?;
        if page
            .items
            .iter()
            .any(|tool| !tool.toolkit.slug.eq_ignore_ascii_case(&self.app) || meta(&tool.slug))
        {
            return Err(Fault::Forbidden);
        }
        Ok(page)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            let wire = self.wire.clone();
            let path = format!("/tool_router/session/{}", self.id);
            runtime.spawn(async move {
                let _ = wire.delete(&path).await;
            });
        }
    }
}

/// The connection `id` to `app` of `user`, or of anyone when `None`, shared
/// or not. `Invalid` when the project has none.
async fn lookup(wire: &Wire, app: &str, id: &str, user: Option<&str>) -> Result<Remote, Fault> {
    let mut query = vec![
        ("connected_account_ids", checked(id)?),
        ("account_type", "ALL"),
    ];
    if let Some(user) = user {
        query.push(("user_ids", user));
    }
    only(wire, &query, checked_app(app)?, id, user).await
}

/// The one connection `query` finds, its app slug in lower case. `Invalid`
/// when that is none, several, or not `id` to `app` of `user`.
async fn only(
    wire: &Wire,
    query: &[(&str, &str)],
    app: &str,
    id: &str,
    user: Option<&str>,
) -> Result<Remote, Fault> {
    let mut page: Page<Remote> = wire.get(CONNECTIONS, query).await?.json(Fault::Invalid)?;
    let (Some(mut remote), true) = (page.items.pop(), page.items.is_empty()) else {
        return Err(Fault::Invalid);
    };
    remote.toolkit.slug.make_ascii_lowercase();
    let another = match (&remote.user_id, user) {
        (Some(owner), Some(user)) => owner != user,
        _ => false,
    };
    if remote.id != id || remote.toolkit.slug != app || another {
        return Err(Fault::Invalid);
    }
    Ok(remote)
}

/// A session configuration for `app` alone with everything off that is
/// neither linking nor running one of the app's own tools. Several of these
/// are otherwise on, or follow the project's settings.
fn closed(user: &str, app: &str) -> Value {
    json!({
        "user_id": user,
        "toolkits": { "enable": [app] },
        "instant": false,
        "manage_connections": { "enable": false },
        "workbench": {
            "enable": false,
            "enable_tool_execution": false,
            "enable_proxy_execution": false,
        },
        "proxy_execute": { "enable": false },
        "search": { "enable": false },
        "execute": { "enable_multi_execute": false },
    })
}

/// The value of `fields` if its only key is `app`.
fn sole<'a>(fields: &'a Value, app: &str) -> Option<&'a Value> {
    let mut fields = fields.as_object()?.iter();
    match (fields.next(), fields.next()) {
        (Some((name, value)), None) if name.eq_ignore_ascii_case(app) => Some(value),
        _ => None,
    }
}

/// Whether `limit` enables the distinct `tools`, in any order, and says
/// nothing else.
fn only_enables(limit: &Value, tools: &[String]) -> bool {
    limit.as_object().is_some_and(|fields| fields.len() == 1)
        && limit["enabled"].as_array().is_some_and(|enabled| {
            enabled.len() == tools.len()
                && tools
                    .iter()
                    .all(|tool| enabled.iter().any(|enabled| enabled == tool))
        })
}

/// Whether the session `answer` describes is limited as asked. A limit
/// Composio does not state is not assumed, except proxy execution, which
/// its documentation says is off outside the workbench when left out.
fn pinned(
    answer: &Value,
    user: &str,
    app: &str,
    connection: &str,
    tools: Option<&[String]>,
) -> bool {
    let config = &answer["config"];
    let tools = match tools {
        Some(tools) => sole(&config["tools"], app).is_some_and(|limit| only_enables(limit, tools)),
        None => true,
    };
    let toolkit = config["toolkits"]["enabled"].as_array().is_some_and(
        |enabled| matches!(enabled.as_slice(), [Value::String(name)] if name.eq_ignore_ascii_case(app)),
    );
    let account = sole(&config["connected_accounts"], app)
        .is_some_and(|connections| *connections == json!([connection]));
    let meta_free = answer["tool_router_tools"].as_array().is_some_and(|tools| {
        tools
            .iter()
            .all(|tool| tool.as_str().is_some_and(|tool| !meta(tool)))
    });
    let proxy = &config["proxy_execute"];
    tools
        && meta_free
        && config["user_id"] == user
        && toolkit
        && account
        && config["instant"] == false
        && config["manage_connections"]["enabled"] == false
        && config["workbench"]["enable"] == false
        && (proxy.is_null() || proxy["enable"] == false)
        && config["multi_account"]["enable"] == false
        && config["search"]["enable"] == false
        && config["execute"]["enable_multi_execute"] == false
}

/// Deletes the connection at `path`; one that is gone is deleted.
async fn delete(wire: &Wire, path: &str) -> Result<(), Fault> {
    #[derive(Deserialize)]
    struct Deleted {
        success: bool,
    }

    let reply = wire.delete(path).await?;
    if reply.status == StatusCode::NOT_FOUND || reply.json::<Deleted>(Fault::Unavailable)?.success {
        Ok(())
    } else {
        Err(Fault::Unavailable)
    }
}

/// `toolkit` when signing in needs nothing but the user: Composio manages
/// an OAuth app for it.
fn app(toolkit: Toolkit) -> Option<App> {
    checked_app(&toolkit.slug).ok()?;
    if toolkit.no_auth || toolkit.composio_managed_auth_schemes.is_empty() {
        return None;
    }
    let name = toolkit.name.trim();
    if name.is_empty() || name.chars().any(char::is_control) {
        return None;
    }
    Some(App {
        name: name[..name.floor_char_boundary(MAX_NAME)].to_owned(),
        slug: toolkit.slug,
    })
}

/// Composio's cursor to the next page, if any.
fn next(cursor: Option<String>) -> Result<Option<String>, Fault> {
    match cursor {
        Some(cursor) if !cursor.is_empty() => {
            checked_cursor(&cursor).map_err(|_| Fault::Unavailable)?;
            Ok(Some(cursor))
        }
        _ => Ok(None),
    }
}

/// `name` when it can be shown and compared as an identity.
fn identity(name: &str) -> Option<&str> {
    let name = name.trim();
    let usable = !name.is_empty()
        && name.len() <= MAX_IDENTITY
        && !name.chars().any(char::is_control)
        && guard::check(name).is_ok();
    usable.then_some(name)
}

/// Whether `identity` can belong to only one account of `app`: the address
/// of a Google account, or a GitHub login. For other apps Composio does not
/// say what the name is.
fn unique(app: &str, identity: &str) -> bool {
    if app == "gmail" || app.starts_with("google") {
        return identity
            .split_once('@')
            .is_some_and(|(user, host)| !user.is_empty() && host.contains('.'))
            && !identity.contains(char::is_whitespace);
    }
    app == "github"
        && identity
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

/// Whether `url` is a Connect Link: `https`, one of [`LINK_HOSTS`] on the
/// default port, a path below `/link/`, no user info, no fragment.
fn connect_link(url: &str) -> bool {
    Url::parse(url).is_ok_and(|url| {
        url.scheme() == "https"
            && url
                .host_str()
                .is_some_and(|host| LINK_HOSTS.contains(&host))
            && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none()
            && url.fragment().is_none()
            && url
                .path()
                .strip_prefix("/link/")
                .is_some_and(|token| !token.is_empty())
    })
}

/// The MCP result of an execute `answer`.
fn outcome(answer: &Value) -> Result<Value, Fault> {
    let error = answer["error"].as_str().filter(|error| !error.is_empty());
    let data = &answer["data"];
    let (failed, text) = match answer["result_type"].as_str() {
        Some("completed") => (false, data.to_string()),
        Some("failed") => (true, error.map_or_else(|| data.to_string(), str::to_owned)),
        Some("blocked") => {
            let ran = answer["reason"]["type"] != "request_blocked";
            let text = if ran {
                "Composio ran the tool but a rule of the project withheld its result."
            } else {
                "A rule of the Composio project blocked the call. The tool did not run."
            };
            (true, text.to_owned())
        }
        Some("input_required") => (
            true,
            "Composio asked for further input or approval, which is not supported. The tool did \
             not run."
                .to_owned(),
        ),
        _ => return Err(Fault::Unavailable),
    };
    Ok(json!({ "isError": failed, "content": [{ "type": "text", "text": text }] }))
}

#[cfg(not(test))]
fn base(_key: &str) -> Cow<'static, str> {
    Cow::Borrowed(wire::BASE)
}

/// Mock hosts by the fake key that uses them, so parallel tests stay apart.
#[cfg(test)]
static ENDPOINTS: std::sync::Mutex<std::collections::BTreeMap<String, String>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

/// Sends every later [`Client`] made with `key` to the loopback mock `base`
/// (`http://127.0.0.1:PORT`). A key without one reaches nothing.
#[cfg(test)]
pub(crate) fn test_endpoint(key: &str, base: &str) {
    ENDPOINTS
        .lock()
        .expect("mock endpoints")
        .insert(key.to_owned(), base.to_owned());
}

#[cfg(test)]
fn base(key: &str) -> Cow<'static, str> {
    let endpoints = ENDPOINTS.lock().expect("mock endpoints");
    endpoints
        .get(key)
        .cloned()
        .map_or(Cow::Borrowed(wire::BASE), Cow::Owned)
}
