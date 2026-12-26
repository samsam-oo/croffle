//! Signing in to an MCP server from the app window.
//!
//! The engine stays the OAuth client: it finds the authorization server,
//! keeps the PKCE verifier, and exchanges the code. The app asks the engine
//! to start, opens the page that the engine names in the system browser,
//! and hands the browser's answer from `127.0.0.1` back to the engine, so an
//! engine at any address can be used. No address, code, or key of a sign-in
//! crosses the IPC boundary, and no error carries one.
//!
//! A sign-in uses the device key and the engine of the session it was
//! started in, and ends with that session.

mod callback;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use reqwest::header::{CONTENT_TYPE, COOKIE, HeaderMap, HeaderValue, SET_COOKIE};
use reqwest::redirect::Policy;
use reqwest::{Client, Response, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio::time::timeout;
use url::Url;
use zeroize::Zeroizing;

use crate::shell::Session;
use crate::{FORBIDDEN, INVALID, UNAVAILABLE};
use callback::Callback;

/// The engine does not know the device key, or there is none.
pub const UNAUTHORIZED: &str = "unauthorized";
/// Too many sign-ins at once.
const LIMITED: &str = "limited";
/// The sign-in was cancelled, or another one for the server replaced it.
const CONFLICT: &str = "conflict";
/// The engine started the sign-in, but the browser did not open.
const OPEN_FAILED: &str = "open_failed";

/// The refusals of the engine that are passed on. Any other is
/// [`UNAVAILABLE`].
const REFUSALS: [&str; 7] = [
    FORBIDDEN,
    UNAUTHORIZED,
    INVALID,
    LIMITED,
    CONFLICT,
    UNAVAILABLE,
    "not_found",
];

/// Names the port of [`Callback`] to the engine, which sends the browser to
/// no other address of this device.
const PORT_HEADER: &str = "x-croffle-mcp-port";
/// Name prefix of the cookie that binds a sign-in to its browser, here to
/// the app; the server ID follows.
const COOKIE_PREFIX: &str = "croffle_mcp_oauth_";

/// The engine's limit for the registered servers.
const MAX_SIGN_INS: usize = 32;
/// The engine's limit for the body of a start.
const MAX_REQUEST_BYTES: usize = 4 * 1024;
const MAX_ANSWER_BYTES: usize = 64 * 1024;
/// More than the engine's own limit of 60 seconds for either request.
const ENGINE_TIMEOUT: Duration = Duration::from_secs(75);
/// How long the engine waits for the browser to come back.
const LIFETIME: Duration = Duration::from_secs(600);

/// What the page asks for: a new sign-in, or one that the AI requested and
/// the user approves with it.
pub struct Request {
    id: String,
    path: &'static str,
    body: Vec<u8>,
}

impl Request {
    /// `None` unless `value` is `{"id","approval_id"}`, with the approval as
    /// a positive decimal, or `{"id","client_id"?,"scope"?}`.
    pub fn parse(value: Value) -> Option<Self> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Fields {
            id: String,
            approval_id: Option<String>,
            client_id: Option<String>,
            scope: Option<String>,
        }

        let fields: Fields = serde_json::from_value(value).ok()?;
        let id = fields.id;
        if id.len() != 32 || !id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return None;
        }
        let (path, body) = match (fields.approval_id, fields.client_id, fields.scope) {
            (Some(approval), None, None) => {
                let approval = approval
                    .parse::<i64>()
                    .ok()
                    .filter(|number| *number > 0 && number.to_string() == approval)?;
                let body = json!({"action": "approve", "approval_id": approval, "values": {}});
                ("/api/manage", body)
            }
            (Some(_), _, _) => return None,
            (None, client_id, scope) => {
                let mut body = json!({"op": "start", "id": id});
                for (name, value) in [("client_id", client_id), ("scope", scope)] {
                    if let Some(value) = value {
                        body[name] = value.into();
                    }
                }
                ("/api/mcp/oauth", body)
            }
        };
        let body = body.to_string().into_bytes();
        (body.len() <= MAX_REQUEST_BYTES).then_some(Self { id, path, body })
    }

    /// The registered MCP server to sign in to.
    pub fn id(&self) -> &str {
        &self.id
    }
}

/// The sign-ins in progress, at most one per MCP server. Kept as managed
/// state. A sign-in lasts as long as its sender is in the map.
#[derive(Clone, Default)]
pub struct SignIns(Arc<Mutex<HashMap<String, watch::Sender<()>>>>);

impl SignIns {
    /// Begins a sign-in to server `id`, which ends an earlier one.
    pub fn begin(&self, id: &str) -> Result<SignIn, &'static str> {
        let mut open = self.lock();
        if open.len() >= MAX_SIGN_INS && !open.contains_key(id) {
            return Err(LIMITED);
        }
        let sender = watch::Sender::new(());
        let current = sender.subscribe();
        open.insert(id.to_owned(), sender);
        drop(open);
        Ok(SignIn {
            all: self.clone(),
            id: id.to_owned(),
            current,
        })
    }

    pub fn cancel(&self, id: &str) {
        self.lock().remove(id);
    }

    pub fn cancel_all(&self) {
        self.lock().clear();
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, watch::Sender<()>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A sign-in in progress. Ends when dropped, or through [`SignIns`].
pub struct SignIn {
    all: SignIns,
    id: String,
    current: watch::Receiver<()>,
}

impl Drop for SignIn {
    fn drop(&mut self) {
        let mut open = self.all.lock();
        // Otherwise the entry is gone or belongs to a later sign-in.
        if self.current.has_changed().is_ok() {
            open.remove(&self.id);
        }
    }
}

impl SignIn {
    /// Waits until the sign-in is cancelled or replaced.
    async fn cancelled(&self) {
        let mut current = self.current.clone();
        // Nothing is ever sent.
        while current.changed().await.is_ok() {}
    }

    /// Asks the engine of `session` to start with `request`, and passes the
    /// page to sign in on to `open`, which returns whether the browser took
    /// it. Success means only that: the browser's answer is awaited in the
    /// background, and the engine knows how it ended.
    pub async fn start<F>(
        self,
        session: Session,
        key: Zeroizing<String>,
        request: Request,
        open: impl FnOnce(Url) -> F,
    ) -> Result<(), &'static str>
    where
        F: Future<Output = bool>,
    {
        let callback = Callback::bind().await.map_err(|_| UNAVAILABLE)?;
        let engine = Engine::new(&session, key, callback.port()).ok_or(UNAVAILABLE)?;
        let redirect_uri = callback.redirect_uri();
        let started = tokio::select! {
            biased;
            () = session.closed() => return Err(FORBIDDEN),
            () = self.cancelled() => return Err(CONFLICT),
            started = engine.start(&request, &redirect_uri) => started?,
        };
        let Started {
            page,
            state,
            cookie,
        } = started;
        // Before the browser opens: it can be back before `open` returns.
        let waiting = tauri::async_runtime::spawn(async move {
            tokio::select! {
                biased;
                () = session.closed() => {}
                () = self.cancelled() => {}
                () = relay(callback, &engine, state, &cookie) => {}
            }
        });
        if open(page).await {
            Ok(())
        } else {
            waiting.abort();
            Err(OPEN_FAILED)
        }
    }
}

/// Hands the browser's answer to the engine, once.
async fn relay(
    mut callback: Callback,
    engine: &Engine,
    state: Zeroizing<String>,
    cookie: &HeaderValue,
) {
    let Ok((browser, query)) = timeout(LIFETIME, callback.receive(state)).await else {
        return;
    };
    let connected = engine.finish(cookie, &query).await;
    callback.finish(browser, connected).await;
}

/// The engine that a sign-in was started at.
struct Engine {
    client: Client,
    origin: Url,
    key: Zeroizing<String>,
    port: u16,
}

/// A sign-in that the engine has started.
struct Started {
    /// The authorization server's page.
    page: Url,
    state: Zeroizing<String>,
    /// The `Cookie` header of the callback.
    cookie: HeaderValue,
}

impl Engine {
    fn new(session: &Session, key: Zeroizing<String>, port: u16) -> Option<Self> {
        // The key goes to this origin only: neither through a proxy nor
        // where a redirect leads.
        #[cfg(target_os = "android")]
        let builder = crate::android::http_client();
        #[cfg(not(target_os = "android"))]
        let builder = Client::builder();
        let client = builder
            .redirect(Policy::none())
            .retry(reqwest::retry::never())
            .no_proxy()
            .timeout(ENGINE_TIMEOUT)
            .build()
            .ok()?;
        Some(Self {
            client,
            origin: session.engine().origin.url().clone(),
            key,
            port,
        })
    }

    async fn start(&self, request: &Request, redirect_uri: &str) -> Result<Started, &'static str> {
        #[derive(Deserialize)]
        struct Page {
            url: String,
        }
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Answer {
            Started(Page),
            Approved { private: Page },
        }
        #[derive(Deserialize)]
        struct Refusal<'a> {
            error: &'a str,
        }

        let response = self
            .post(request.path, None, request.body.clone())
            .await
            .ok_or(UNAVAILABLE)?;
        let status = response.status();
        let cookie = cookie(response.headers(), &request.id);
        let body = read(response).await.ok_or(UNAVAILABLE)?;
        if status != StatusCode::OK {
            let refusal = serde_json::from_slice::<Refusal<'_>>(&body).ok();
            return Err(refusal
                .and_then(|refusal| REFUSALS.into_iter().find(|code| *code == refusal.error))
                .unwrap_or(UNAVAILABLE));
        }
        let (Answer::Started(Page { url })
        | Answer::Approved {
            private: Page { url },
        }) = serde_json::from_slice(&body).map_err(|_| UNAVAILABLE)?;
        let (page, state) = sign_in_page(&url, redirect_uri).ok_or(UNAVAILABLE)?;
        Ok(Started {
            page,
            state,
            cookie: cookie.ok_or(UNAVAILABLE)?,
        })
    }

    /// Hands over the raw `query` of the callback; whether the server is
    /// connected now.
    async fn finish(&self, cookie: &HeaderValue, query: &str) -> bool {
        #[derive(Deserialize)]
        struct Done {
            ok: bool,
        }

        let body = json!({"query": query}).to_string().into_bytes();
        let Some(response) = self.post(callback::PATH, Some(cookie), body).await else {
            return false;
        };
        response.status() == StatusCode::OK
            && read(response)
                .await
                .is_some_and(|body| serde_json::from_slice::<Done>(&body).is_ok_and(|done| done.ok))
    }

    async fn post(
        &self,
        path: &str,
        cookie: Option<&HeaderValue>,
        body: Vec<u8>,
    ) -> Option<Response> {
        let mut url = self.origin.clone();
        url.set_path(path);
        let mut request = self
            .client
            .post(url)
            .bearer_auth(self.key.as_str())
            .header(PORT_HEADER, self.port)
            .header(CONTENT_TYPE, "application/json")
            .body(body);
        if let Some(cookie) = cookie {
            request = request.header(COOKIE, cookie);
        }
        // Dropped: the error names the URL.
        request.send().await.ok()
    }
}

/// The body, `None` when it breaks off or is too long.
async fn read(mut response: Response) -> Option<Zeroizing<Vec<u8>>> {
    let mut body = Zeroizing::new(Vec::new());
    while let Some(chunk) = response.chunk().await.ok()? {
        if body.len() + chunk.len() > MAX_ANSWER_BYTES {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    Some(body)
}

/// The cookie that the engine set for a sign-in to server `id`, as sent back
/// to it. `None` unless there is exactly one; an answer about another
/// server, or to another approval, has none.
fn cookie(headers: &HeaderMap, id: &str) -> Option<HeaderValue> {
    let name = format!("{COOKIE_PREFIX}{id}");
    let mut found = None;
    for set in headers.get_all(SET_COOKIE) {
        let pair = set.to_str().ok()?.split(';').next()?;
        let Some((_, value)) = pair.split_once('=').filter(|(key, _)| *key == name) else {
            continue;
        };
        if !random(value) || found.replace(pair).is_some() {
            return None;
        }
    }
    let mut cookie = HeaderValue::from_str(found?).ok()?;
    cookie.set_sensitive(true);
    Some(cookie)
}

/// Checks the authorization URL that the engine answered with, and returns
/// it with its `state`. It must be an `https` page that asks for a code with
/// PKCE and sends the browser back to `redirect_uri`. Only the returned URL
/// may be opened, never `input`, which another parser could read
/// differently.
fn sign_in_page(input: &str, redirect_uri: &str) -> Option<(Url, Zeroizing<String>)> {
    let page = Url::parse(input).ok()?;
    if page.scheme() != "https"
        || !page.username().is_empty()
        || page.password().is_some()
        || page.fragment().is_some()
    {
        return None;
    }
    let only = |name: &str| {
        let mut values = page.query_pairs().filter(|(key, _)| key == name);
        let (_, value) = values.next()?;
        values.next().is_none().then_some(value)
    };
    let state = Zeroizing::new(only("state")?.into_owned());
    let valid = only("response_type")? == "code"
        && only("code_challenge_method")? == "S256"
        && random(&only("code_challenge")?)
        && random(&state)
        && only("redirect_uri")? == redirect_uri
        && !only("client_id")?.is_empty();
    valid.then_some((page, state))
}

/// Whether `value` is 32 bytes as URL-safe base64 without padding, the form
/// of the engine's random values and of a PKCE challenge.
fn random(value: &str) -> bool {
    value.len() == 43
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

#[cfg(test)]
mod tests;
