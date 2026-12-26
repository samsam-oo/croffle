//! The remote MCP client: one Streamable HTTP session per operation.
//!
//! [`request`] checks the endpoint as [`validate`] does, resolves and pins
//! its addresses (see [`address`]), then runs a whole session:
//!
//! 1. `initialize` (JSON-RPC id 1) offering [`PROTOCOL_VERSIONS`]`[0]`
//!    with no client capabilities; the server must answer one of
//!    [`PROTOCOL_VERSIONS`]. An `Mcp-Session-Id` it sets (visible ASCII,
//!    at most [`MAX_SESSION_ID_BYTES`]) and the negotiated
//!    `MCP-Protocol-Version` go with every later request.
//! 2. `notifications/initialized`; any 2xx answer is accepted.
//! 3. The caller's `authorize` future, awaited once; its error ends the
//!    session before the operation is sent.
//! 4. The operation (JSON-RPC id 2), `tools/list` or `tools/call`.
//! 5. `DELETE` of the session, best effort, also after a failure; a
//!    session dropped mid-way is deleted from a spawned task.
//!
//! Every POST accepts `application/json` and `text/event-stream`. A JSON
//! answer is one message or a batch; a stream is read until the message
//! answering the request's id, ignoring notifications and other ids. The
//! server's `ping` requests on a stream are answered, every other server
//! request gets "method not found" (no capabilities are offered). A stream
//! that ends early is resumed with `GET` and `Last-Event-ID` after the
//! server's `retry` delay (at most [`MAX_RETRY_DELAY`]), at most
//! [`MAX_RESUMES`] times; without an event ID it is a failure.
//!
//! Bounds: [`HANDSHAKE_TIMEOUT`] for steps 1 and 2, [`LIST_TIMEOUT`] or
//! [`CALL_TIMEOUT`] for step 4 with its resumes, [`CLOSE_TIMEOUT`] for
//! step 5, plus the shared connect timeout; a JSON body or stream event of
//! at most [`MAX_BODY_BYTES`], at most [`MAX_STREAM_BYTES`] of streams per
//! operation. Redirects are never followed, proxies never used, nothing is
//! retried, and no cookie or custom header is ever sent. The only
//! credential is a caller's OAuth [`Bearer`]: a sensitive `Authorization`
//! header on every request of its session (each POST, resuming GET, and the
//! closing DELETE), all to the endpoint URL itself, which must then also
//! pass [`address::secure`].
//!
//! Faults: a refused URL, method, or params, and JSON-RPC errors -32600,
//! -32601, and -32602 are `Invalid`; an address the endpoint may not reach,
//! or a bearer for an endpoint that may not carry one, is `Forbidden`;
//! HTTP 401 and 403 are `Unauthorized` (a 401 also marks the bearer
//! [rejected](Bearer::rejected); a 403 does not), 429 `Limited`;
//! every other status (redirects too), transport failure, timeout,
//! oversized or malformed answer, unsupported protocol version, or other
//! JSON-RPC error is `Unavailable`. Server error texts are dropped. A tool
//! result with `isError` is a result. URLs, bodies, and session IDs are
//! never logged.

mod address;
mod sse;

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, HeaderValue};
use reqwest::{RequestBuilder, Response, StatusCode};
use serde_json::{Value, json};
use tokio::time::{Instant, timeout_at};
use url::Url;
use zeroize::Zeroizing;

use self::address::Listed;
use crate::Fault;
use crate::outbound::MAX_BODY_BYTES;

/// Protocol versions with Streamable HTTP, newest (offered) first.
const PROTOCOL_VERSIONS: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];
/// Time for `initialize` and `notifications/initialized` together.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);
/// Time for a `tools/list` answer.
const LIST_TIMEOUT: Duration = Duration::from_secs(60);
/// Time for a `tools/call` answer.
const CALL_TIMEOUT: Duration = Duration::from_secs(300);
/// Time for the closing `DELETE`.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(5);
/// Stream bytes one operation may read across resumes.
const MAX_STREAM_BYTES: usize = 4 * MAX_BODY_BYTES;
/// Times one answer's stream may be resumed.
const MAX_RESUMES: usize = 8;
/// Longest reconnection delay honored.
const MAX_RETRY_DELAY: Duration = Duration::from_secs(5);
/// Server requests answered per stream.
const MAX_SERVER_REQUESTS: usize = 16;
/// Longest session ID accepted.
const MAX_SESSION_ID_BYTES: usize = 1024;
const INITIALIZE_ID: i64 = 1;
const REQUEST_ID: i64 = 2;
/// JSON-RPC errors that blame the request.
const REQUEST_ERRORS: [i64; 3] = [-32600, -32601, -32602];

const SESSION_ID: &str = "mcp-session-id";
const PROTOCOL_VERSION: &str = "mcp-protocol-version";
const LAST_EVENT_ID: &str = "last-event-id";
const JSON: &str = "application/json";
const EVENT_STREAM: &str = "text/event-stream";

/// `Ok` when `url` is an endpoint [`request`] may contact: `https` to a
/// public host, or exactly a URL the operator listed in
/// `CROFFLE_MCP_ENDPOINTS` (which may be `http` and private). Otherwise
/// [`Fault::Invalid`]. Nothing is resolved or contacted.
pub(crate) fn validate(url: &str) -> Result<(), Fault> {
    address::check(url, Listed::from_env()).map(drop)
}

/// `url` parsed when the engine may contact it for OAuth (discovery,
/// registration, tokens) or send a browser there (authorization): an
/// endpoint [`validate`] allows that also passes [`address::secure`], so
/// `https`, or exactly listed `http` to a loopback IP literal or
/// `localhost`. Otherwise [`Fault::Invalid`]. Nothing is resolved or
/// contacted.
pub(crate) fn oauth_endpoint(url: &str) -> Result<Url, Fault> {
    let (parsed, reach) = address::check(url, Listed::from_env())?;
    address::secure(&parsed, reach)?;
    Ok(parsed)
}

/// An HTTP client for the OAuth URL `url` alone, checked as
/// [`oauth_endpoint`] does and pinned to its addresses as MCP endpoints
/// are: never redirected or proxied, with the shared connect timeout.
/// `Forbidden` for an address it may not reach, `Unavailable` when its name
/// does not resolve; nothing is contacted.
pub(crate) async fn oauth_client(url: &str) -> Result<reqwest::Client, Fault> {
    let (parsed, reach) = address::check(url, Listed::from_env())?;
    let reach = address::secure(&parsed, reach)?;
    address::client(&parsed, reach).await
}

/// `url` parsed when it may be the target of an outgoing webhook: `https`
/// to a public host, whatever the operator listed. It may carry a
/// credential, so it must never be logged or shown. Otherwise
/// [`Fault::Invalid`]. Nothing is resolved or contacted.
pub(crate) fn webhook_endpoint(url: &str) -> Result<Url, Fault> {
    address::webhook(url)
}

/// An HTTP client for `url`, from [`webhook_endpoint`], pinned to its
/// public addresses as MCP endpoints are: never redirected, proxied, or
/// retried. `Forbidden` for a nonpublic address, `Unavailable` when its
/// name does not resolve; nothing is contacted.
pub(crate) async fn webhook_client(url: &Url) -> Result<reqwest::Client, Fault> {
    address::client(url, address::Reach::Public).await
}

/// An OAuth access token sent as `Authorization: Bearer` with every request
/// of one session. Its header is sensitive; it is never logged or shown.
pub(crate) struct Bearer {
    header: HeaderValue,
    rejected: AtomicBool,
}

impl Bearer {
    /// The bearer of `token`: visible ASCII without spaces, else
    /// [`Fault::Unavailable`] (the authorization server issued nothing
    /// usable).
    pub(crate) fn new(token: &str) -> Result<Self, Fault> {
        if token.is_empty() || !token.bytes().all(|byte| (0x21..=0x7e).contains(&byte)) {
            return Err(Fault::Unavailable);
        }
        let mut value = Zeroizing::new(Vec::with_capacity(7 + token.len()));
        value.extend_from_slice(b"Bearer ");
        value.extend_from_slice(token.as_bytes());
        let mut header = HeaderValue::from_bytes(&value).map_err(|_| Fault::Unavailable)?;
        header.set_sensitive(true);
        Ok(Self {
            header,
            rejected: AtomicBool::new(false),
        })
    }

    /// Whether the server answered a request carrying it with HTTP 401.
    pub(crate) fn rejected(&self) -> bool {
        self.rejected.load(Ordering::Relaxed)
    }
}

/// The result of `method` (`tools/list` or `tools/call`) with `params` (an
/// object, or null for none) at the MCP server `url`, in a session of its
/// own, authorized by `bearer` if any. `authorize` is awaited once, after
/// the handshake and right before the request is sent; its error is
/// returned and the request is not sent. Nothing is ever retried, also
/// after a 401.
pub(crate) async fn request(
    url: &str,
    method: &str,
    params: Value,
    bearer: Option<&Bearer>,
    authorize: impl Future<Output = Result<(), Fault>> + Send,
) -> Result<Value, Fault> {
    exchange(url, method, params, bearer, authorize, Listed::from_env()).await
}

async fn exchange(
    url: &str,
    method: &str,
    params: Value,
    bearer: Option<&Bearer>,
    authorize: impl Future<Output = Result<(), Fault>> + Send,
    listed: &Listed,
) -> Result<Value, Fault> {
    let limit = match method {
        "tools/list" => LIST_TIMEOUT,
        "tools/call" => CALL_TIMEOUT,
        _ => return Err(Fault::Invalid),
    };
    let mut message = json!({ "jsonrpc": "2.0", "id": REQUEST_ID, "method": method });
    match params {
        Value::Null => {}
        params @ Value::Object(_) => message["params"] = params,
        _ => return Err(Fault::Invalid),
    }
    let (endpoint, reach) = address::check(url, listed)?;
    let reach = match bearer {
        Some(_) => address::secure(&endpoint, reach).map_err(|_| Fault::Forbidden)?,
        None => reach,
    };
    let client = address::client(&endpoint, reach).await?;
    let session = Session::open(client, endpoint, bearer).await?;
    let outcome: Result<Value, Fault> = async {
        authorize.await?;
        let deadline = Instant::now() + limit;
        timeout_at(deadline, session.call(&message, REQUEST_ID, deadline))
            .await
            .map_err(|_| Fault::Unavailable)?
    }
    .await;
    session.close().await;
    outcome
}

/// One JSON-RPC message from the server, as seen by one awaited request.
enum Incoming {
    /// The answer to the awaited request.
    Answer(Result<Value, Fault>),
    /// A request of the server, with its id.
    Request { id: Value, ping: bool },
    /// A notification or an answer to something else.
    Other,
}

/// One live session. Dropped before [`Session::close`], it deletes itself
/// from a spawned task.
struct Session<'a> {
    client: reqwest::Client,
    endpoint: Url,
    bearer: Option<&'a Bearer>,
    id: Option<HeaderValue>,
    version: Option<HeaderValue>,
}

impl<'a> Session<'a> {
    async fn open(
        client: reqwest::Client,
        endpoint: Url,
        bearer: Option<&'a Bearer>,
    ) -> Result<Self, Fault> {
        let mut session = Self {
            client,
            endpoint,
            bearer,
            id: None,
            version: None,
        };
        let deadline = Instant::now() + HANDSHAKE_TIMEOUT;
        timeout_at(deadline, session.handshake(deadline))
            .await
            .map_err(|_| Fault::Unavailable)??;
        Ok(session)
    }

    async fn handshake(&mut self, deadline: Instant) -> Result<(), Fault> {
        let initialize = json!({
            "jsonrpc": "2.0",
            "id": INITIALIZE_ID,
            "method": "initialize",
            "params": {
                "protocolVersion": PROTOCOL_VERSIONS[0],
                "capabilities": {},
                "clientInfo": { "name": "croffle", "version": env!("CARGO_PKG_VERSION") },
            },
        });
        let response = self.post(&initialize, deadline).await?;
        if let Some(value) = response.headers().get(SESSION_ID) {
            let bytes = value.as_bytes();
            if bytes.is_empty()
                || bytes.len() > MAX_SESSION_ID_BYTES
                || !bytes.iter().all(|byte| (0x21..=0x7e).contains(byte))
            {
                return Err(Fault::Unavailable);
            }
            let mut id = value.clone();
            id.set_sensitive(true);
            self.id = Some(id);
        }
        let result = self.answer(response, INITIALIZE_ID, deadline).await?;
        let offered = result.get("protocolVersion").and_then(Value::as_str);
        let version = PROTOCOL_VERSIONS
            .into_iter()
            .find(|version| offered == Some(*version))
            .ok_or(Fault::Unavailable)?;
        self.version = Some(HeaderValue::from_static(version));
        let initialized = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        self.post(&initialized, deadline).await?;
        Ok(())
    }

    /// Sends the request `message` with id `id` and reads its answer.
    async fn call(&self, message: &Value, id: i64, deadline: Instant) -> Result<Value, Fault> {
        let response = self.post(message, deadline).await?;
        self.answer(response, id, deadline).await
    }

    /// The result answering `id` in `response`.
    async fn answer(&self, response: Response, id: i64, deadline: Instant) -> Result<Value, Fault> {
        if is_media(&response, JSON) {
            let body = read(response).await?;
            let message: Value = serde_json::from_slice(&body).map_err(|_| Fault::Unavailable)?;
            for message in batch(message) {
                if let Incoming::Answer(answer) = classify(message, id) {
                    return answer;
                }
            }
            Err(Fault::Unavailable)
        } else if is_media(&response, EVENT_STREAM) {
            self.stream(response, id, deadline).await
        } else {
            Err(Fault::Unavailable)
        }
    }

    /// Reads event streams, resuming them, until the answer to `id`.
    async fn stream(
        &self,
        mut response: Response,
        id: i64,
        deadline: Instant,
    ) -> Result<Value, Fault> {
        let mut parser = sse::Parser::new(MAX_BODY_BYTES);
        let mut events = Vec::new();
        let mut total = 0;
        let mut answered = 0;
        let mut resumes = 0;
        loop {
            while let Some(chunk) = response.chunk().await.map_err(|_| Fault::Unavailable)? {
                total += chunk.len();
                if total > MAX_STREAM_BYTES {
                    return Err(Fault::Unavailable);
                }
                parser.feed(&chunk, &mut events)?;
                for data in events.drain(..) {
                    let message: Value =
                        serde_json::from_str(&data).map_err(|_| Fault::Unavailable)?;
                    for message in batch(message) {
                        match classify(message, id) {
                            Incoming::Answer(answer) => return answer,
                            Incoming::Request { id: request, ping }
                                if answered < MAX_SERVER_REQUESTS =>
                            {
                                answered += 1;
                                self.reply(request, ping, deadline).await?;
                            }
                            Incoming::Request { .. } | Incoming::Other => {}
                        }
                    }
                }
            }
            resumes += 1;
            let last = parser.last_id().ok_or(Fault::Unavailable)?;
            if resumes > MAX_RESUMES {
                return Err(Fault::Unavailable);
            }
            let last = HeaderValue::from_str(last).map_err(|_| Fault::Unavailable)?;
            if let Some(delay) = parser.retry() {
                tokio::time::sleep(delay.min(MAX_RETRY_DELAY)).await;
            }
            let get = self
                .with_session(self.client.get(self.endpoint.clone()))
                .header(ACCEPT, EVENT_STREAM)
                .header(LAST_EVENT_ID, last);
            response = send(get, deadline, self.bearer).await?;
            if !is_media(&response, EVENT_STREAM) {
                return Err(Fault::Unavailable);
            }
            parser.resume();
        }
    }

    /// Answers the server's request `id`: `ping` with an empty result,
    /// anything else with "method not found".
    async fn reply(&self, id: Value, ping: bool, deadline: Instant) -> Result<(), Fault> {
        let message = if ping {
            json!({ "jsonrpc": "2.0", "id": id, "result": {} })
        } else {
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": "Method not found" },
            })
        };
        self.post(&message, deadline).await.map(drop)
    }

    /// POSTs one JSON-RPC message; the response is 2xx.
    async fn post(&self, message: &Value, deadline: Instant) -> Result<Response, Fault> {
        let body = serde_json::to_vec(message).map_err(|_| Fault::Invalid)?;
        let post = self
            .with_session(self.client.post(self.endpoint.clone()))
            .header(CONTENT_TYPE, JSON)
            .header(ACCEPT, "application/json, text/event-stream")
            .body(body);
        send(post, deadline, self.bearer).await
    }

    /// `request` with the session ID and protocol version once known, and
    /// the bearer if any.
    fn with_session(&self, mut request: RequestBuilder) -> RequestBuilder {
        if let Some(id) = &self.id {
            request = request.header(SESSION_ID, id.clone());
        }
        self.with_version(request)
    }

    /// `request` with the protocol version once known, and the bearer.
    fn with_version(&self, mut request: RequestBuilder) -> RequestBuilder {
        if let Some(version) = &self.version {
            request = request.header(PROTOCOL_VERSION, version.clone());
        }
        if let Some(bearer) = self.bearer {
            request = request.header(AUTHORIZATION, bearer.header.clone());
        }
        request
    }

    /// The `DELETE` ending the session, once, if the server named one.
    fn delete(&mut self) -> Option<RequestBuilder> {
        let id = self.id.take()?;
        let request = self
            .client
            .delete(self.endpoint.clone())
            .header(SESSION_ID, id)
            .timeout(CLOSE_TIMEOUT);
        Some(self.with_version(request))
    }

    async fn close(mut self) {
        if let Some(request) = self.delete() {
            let _ = request.send().await;
        }
    }
}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        if let Some(request) = self.delete()
            && let Ok(runtime) = tokio::runtime::Handle::try_current()
        {
            runtime.spawn(async move {
                let _ = request.send().await;
            });
        }
    }
}

/// Sends `request`, which carries `bearer` if any, within `deadline`;
/// anything but 2xx is a fault, and a 401 marks `bearer` rejected.
async fn send(
    request: RequestBuilder,
    deadline: Instant,
    bearer: Option<&Bearer>,
) -> Result<Response, Fault> {
    let response = request
        .timeout(deadline.saturating_duration_since(Instant::now()))
        .send()
        .await
        .map_err(|_| Fault::Unavailable)?;
    match response.status() {
        status if status.is_success() => Ok(response),
        StatusCode::UNAUTHORIZED => {
            if let Some(bearer) = bearer {
                bearer.rejected.store(true, Ordering::Relaxed);
            }
            Err(Fault::Unauthorized)
        }
        StatusCode::FORBIDDEN => Err(Fault::Unauthorized),
        StatusCode::TOO_MANY_REQUESTS => Err(Fault::Limited),
        _ => Err(Fault::Unavailable),
    }
}

/// Whether `response` declares the media type `media`, parameters aside.
fn is_media(response: &Response, media: &str) -> bool {
    response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|value| value.trim().eq_ignore_ascii_case(media))
}

/// The body of `response`, at most [`MAX_BODY_BYTES`].
async fn read(mut response: Response) -> Result<Vec<u8>, Fault> {
    if response
        .content_length()
        .is_some_and(|length| length > MAX_BODY_BYTES as u64)
    {
        return Err(Fault::Unavailable);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Fault::Unavailable)? {
        if body.len() + chunk.len() > MAX_BODY_BYTES {
            return Err(Fault::Unavailable);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// The messages of one JSON-RPC message or batch.
fn batch(message: Value) -> Vec<Value> {
    match message {
        Value::Array(messages) => messages,
        message => vec![message],
    }
}

/// What `message` is to the request awaiting the answer `id`.
fn classify(message: Value, id: i64) -> Incoming {
    let Value::Object(mut fields) = message else {
        return Incoming::Other;
    };
    if let Some(method) = fields.get("method").and_then(Value::as_str) {
        let ping = method == "ping";
        return match fields.remove("id") {
            Some(request) if !request.is_null() => Incoming::Request { id: request, ping },
            _ => Incoming::Other,
        };
    }
    if fields.get("id").and_then(Value::as_i64) != Some(id) {
        return Incoming::Other;
    }
    if let Some(error) = fields.get("error") {
        let code = error.get("code").and_then(Value::as_i64);
        let fault = if code.is_some_and(|code| REQUEST_ERRORS.contains(&code)) {
            Fault::Invalid
        } else {
            Fault::Unavailable
        };
        return Incoming::Answer(Err(fault));
    }
    match fields.remove("result") {
        Some(result @ Value::Object(_)) => Incoming::Answer(Ok(result)),
        _ => Incoming::Answer(Err(Fault::Unavailable)),
    }
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;
    use std::sync::{Arc, Mutex};

    use axum::Router;
    use axum::body::Bytes;
    use axum::extract::State;
    use axum::http::{HeaderMap, Method};
    use axum::response::{IntoResponse, Response as Reply};
    use axum::routing::any;
    use reqwest::header::LOCATION;
    use tokio::net::TcpListener;

    use super::*;
    use crate::ingress::IngressPolicy;

    const ACCEPTS: &str = "application/json, text/event-stream";

    /// A loopback MCP server that records one line per request.
    struct Mock {
        /// The protocol version it answers `initialize` with.
        version: &'static str,
        /// Whether it refuses `initialize` with 401.
        deny: bool,
        log: Mutex<Vec<String>>,
        /// The `Authorization` header of each request, `-` for none.
        bearers: Mutex<Vec<String>>,
    }

    impl Mock {
        fn record(&self, line: String) {
            self.log.lock().expect("mock log").push(line);
        }

        fn take(&self) -> Vec<String> {
            std::mem::take(&mut *self.log.lock().expect("mock log"))
        }

        fn take_bearers(&self) -> Vec<String> {
            std::mem::take(&mut *self.bearers.lock().expect("mock bearers"))
        }

        fn saw(&self, prefix: &str) -> bool {
            let log = self.log.lock().expect("mock log");
            log.iter().any(|line| line.starts_with(prefix))
        }
    }

    fn header<'a>(headers: &'a HeaderMap, name: &str) -> &'a str {
        headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("-")
    }

    fn answer(id: &Value, result: Value) -> Value {
        json!({ "jsonrpc": "2.0", "id": id, "result": result })
    }

    fn text(text: &Value) -> Value {
        json!({ "content": [{ "type": "text", "text": text }] })
    }

    fn json_reply(message: Value) -> Reply {
        ([(CONTENT_TYPE, JSON)], message.to_string()).into_response()
    }

    fn events(body: String) -> Reply {
        ([(CONTENT_TYPE, EVENT_STREAM)], body).into_response()
    }

    async fn endpoint(
        State(mock): State<Arc<Mock>>,
        method: Method,
        headers: HeaderMap,
        body: Bytes,
    ) -> Reply {
        let session = header(&headers, SESSION_ID);
        let version = header(&headers, PROTOCOL_VERSION);
        mock.bearers
            .lock()
            .expect("mock bearers")
            .push(header(&headers, "authorization").to_owned());
        if method == Method::DELETE {
            mock.record(format!("DELETE session={session} version={version}"));
            return StatusCode::OK.into_response();
        }
        if method == Method::GET {
            let last = header(&headers, LAST_EVENT_ID);
            mock.record(format!(
                "GET session={session} version={version} last={last}"
            ));
            let resumed = answer(&json!(REQUEST_ID), text(&json!("resumed")));
            return events(format!("id: e2\ndata: {resumed}\n\n"));
        }
        if header(&headers, "accept") != ACCEPTS || header(&headers, "content-type") != JSON {
            mock.record("bad headers".into());
        }
        let message: Value = serde_json::from_slice(&body).unwrap_or_default();
        let id = message.get("id").cloned().unwrap_or_default();
        let Some(name) = message.get("method").and_then(Value::as_str) else {
            mock.record(format!(
                "reply {id} {} session={session}",
                message["result"]
            ));
            return StatusCode::ACCEPTED.into_response();
        };
        mock.record(format!("POST {name} session={session} version={version}"));
        match name {
            "initialize" if mock.deny => StatusCode::UNAUTHORIZED.into_response(),
            "initialize" => {
                let offered = &message["params"]["protocolVersion"];
                let version = if *offered == PROTOCOL_VERSIONS[0] {
                    mock.version
                } else {
                    "-"
                };
                let mut reply = json_reply(answer(
                    &id,
                    json!({
                        "protocolVersion": version,
                        "capabilities": { "tools": {} },
                        "serverInfo": { "name": "mock", "version": "1" },
                    }),
                ));
                reply
                    .headers_mut()
                    .insert(SESSION_ID, HeaderValue::from_static("s-1"));
                reply
            }
            "notifications/initialized" => StatusCode::ACCEPTED.into_response(),
            "tools/list" => json_reply(answer(
                &id,
                json!({ "tools": [{ "name": "echo", "inputSchema": { "type": "object" } }] }),
            )),
            "tools/call" => call(&id, &message["params"]),
            _ => StatusCode::BAD_REQUEST.into_response(),
        }
    }

    /// `echo` streams its answer after a notification, a ping, and an
    /// answer to another id; `resume` ends its stream before answering;
    /// `fails` is a tool error; `redirect` redirects; `unauthorized` and
    /// `forbidden` answer 401 and 403; others are unknown.
    fn call(id: &Value, params: &Value) -> Reply {
        match params["name"].as_str() {
            Some("unauthorized") => StatusCode::UNAUTHORIZED.into_response(),
            Some("forbidden") => StatusCode::FORBIDDEN.into_response(),
            Some("echo") => events(format!(
                ": keep-alive\n\nevent: message\ndata: {}\n\ndata: {}\n\ndata: {}\r\n\r\ndata: {}\n\n",
                json!({ "jsonrpc": "2.0", "method": "notifications/progress", "params": { "progressToken": 1, "progress": 1 } }),
                json!({ "jsonrpc": "2.0", "id": "p1", "method": "ping" }),
                answer(&json!(7), json!({})),
                answer(id, text(&params["arguments"]["text"])),
            )),
            Some("resume") => events("id: e1\nretry: 10\ndata:\n\n".into()),
            Some("fails") => json_reply(answer(
                id,
                json!({ "content": [{ "type": "text", "text": "no" }], "isError": true }),
            )),
            Some("redirect") => (
                StatusCode::TEMPORARY_REDIRECT,
                [(LOCATION, "http://127.0.0.1:9/mcp")],
            )
                .into_response(),
            _ => json_reply(json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32602, "message": "Unknown tool" },
            })),
        }
    }

    /// The mock, its URL, and a list naming exactly that URL.
    async fn start(version: &'static str, deny: bool) -> (Arc<Mock>, String, Listed) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind mock");
        let addr: SocketAddr = listener.local_addr().expect("mock address");
        let mock = Arc::new(Mock {
            version,
            deny,
            log: Mutex::default(),
            bearers: Mutex::default(),
        });
        let app = Router::new()
            .route("/mcp", any(endpoint))
            .with_state(Arc::clone(&mock));
        tokio::spawn(crate::server::serve(
            listener,
            app,
            IngressPolicy::default(),
            std::future::pending(),
        ));
        let url = format!("http://{addr}/mcp");
        let listed = Listed::parse(&url);
        (mock, url, listed)
    }

    fn allow() -> std::future::Ready<Result<(), Fault>> {
        std::future::ready(Ok(()))
    }

    fn session(lines: &[&str]) -> Vec<String> {
        let mut log = vec![
            "POST initialize session=- version=-".to_owned(),
            "POST notifications/initialized session=s-1 version=2025-06-18".to_owned(),
        ];
        log.extend(lines.iter().map(|line| (*line).to_owned()));
        log.push("DELETE session=s-1 version=2025-06-18".to_owned());
        log
    }

    #[tokio::test]
    async fn lists_and_calls_tools_in_whole_sessions() {
        let (mock, url, listed) = start("2025-06-18", false).await;
        let tools = exchange(&url, "tools/list", json!({}), None, allow(), &listed)
            .await
            .expect("tools listed");
        assert_eq!(tools["tools"][0]["name"], "echo");
        assert_eq!(
            mock.take(),
            session(&["POST tools/list session=s-1 version=2025-06-18"])
        );

        let params = json!({ "name": "echo", "arguments": { "text": "hi" } });
        let result = exchange(&url, "tools/call", params, None, allow(), &listed)
            .await
            .expect("tool called");
        assert_eq!(result, text(&json!("hi")));
        assert_eq!(
            mock.take(),
            session(&[
                "POST tools/call session=s-1 version=2025-06-18",
                "reply \"p1\" {} session=s-1",
            ])
        );

        let params = json!({ "name": "resume", "arguments": {} });
        let result = exchange(&url, "tools/call", params, None, allow(), &listed)
            .await
            .expect("stream resumed");
        assert_eq!(result, text(&json!("resumed")));
        assert_eq!(
            mock.take(),
            session(&[
                "POST tools/call session=s-1 version=2025-06-18",
                "GET session=s-1 version=2025-06-18 last=e1",
            ])
        );

        let params = json!({ "name": "fails", "arguments": {} });
        let result = exchange(&url, "tools/call", params, None, allow(), &listed)
            .await
            .expect("tool errors are results");
        assert_eq!(result["isError"], true);
        assert!(mock.take_bearers().iter().all(|bearer| bearer == "-"));
    }

    #[tokio::test]
    async fn a_bearer_goes_with_every_request_of_its_session() {
        let (mock, url, listed) = start("2025-06-18", false).await;
        let bearer = Bearer::new("user:grant:Secret.1~").expect("bearer");
        let params = json!({ "name": "resume", "arguments": {} });
        let result = exchange(&url, "tools/call", params, Some(&bearer), allow(), &listed)
            .await
            .expect("stream resumed");
        assert_eq!(result, text(&json!("resumed")));
        assert_eq!(
            mock.take(),
            session(&[
                "POST tools/call session=s-1 version=2025-06-18",
                "GET session=s-1 version=2025-06-18 last=e1",
            ])
        );
        assert_eq!(mock.take_bearers(), vec!["Bearer user:grant:Secret.1~"; 5]);
        assert!(!bearer.rejected());

        for token in ["", "two words", "line\nbreak", "caf\u{e9}"] {
            assert_eq!(
                Bearer::new(token).err(),
                Some(Fault::Unavailable),
                "{token:?}"
            );
        }
    }

    #[tokio::test]
    async fn only_a_401_rejects_the_bearer_and_nothing_is_resent() {
        let (mock, url, listed) = start("2025-06-18", false).await;
        let call = |name: &str| json!({ "name": name, "arguments": {} });
        for (name, rejected) in [("unauthorized", true), ("forbidden", false)] {
            let bearer = Bearer::new("opaque-token").expect("bearer");
            assert_eq!(
                exchange(
                    &url,
                    "tools/call",
                    call(name),
                    Some(&bearer),
                    allow(),
                    &listed
                )
                .await,
                Err(Fault::Unauthorized),
                "{name}"
            );
            assert_eq!(bearer.rejected(), rejected, "{name}");
            assert_eq!(
                mock.take(),
                session(&["POST tools/call session=s-1 version=2025-06-18"]),
                "{name}"
            );
        }

        let (mock, url, listed) = start("2025-06-18", true).await;
        let bearer = Bearer::new("opaque-token").expect("bearer");
        assert_eq!(
            exchange(
                &url,
                "tools/list",
                Value::Null,
                Some(&bearer),
                allow(),
                &listed
            )
            .await,
            Err(Fault::Unauthorized)
        );
        assert!(bearer.rejected());
        assert_eq!(mock.take(), vec!["POST initialize session=- version=-"]);
    }

    #[tokio::test]
    async fn a_bearer_needs_https_or_listed_loopback_http() {
        let url = "http://10.0.0.2:9/mcp";
        let listed = Listed::parse(url);
        let bearer = Bearer::new("opaque-token").expect("bearer");
        assert_eq!(
            exchange(
                url,
                "tools/list",
                Value::Null,
                Some(&bearer),
                allow(),
                &listed
            )
            .await,
            Err(Fault::Forbidden)
        );
        assert!(!bearer.rejected());
    }

    #[tokio::test]
    async fn server_errors_become_faults() {
        let (mock, url, listed) = start("2025-06-18", false).await;
        let call = |name: &str| json!({ "name": name, "arguments": {} });
        assert_eq!(
            exchange(&url, "tools/call", call("missing"), None, allow(), &listed).await,
            Err(Fault::Invalid)
        );
        assert_eq!(
            exchange(&url, "tools/call", call("redirect"), None, allow(), &listed).await,
            Err(Fault::Unavailable)
        );
        assert!(!mock.saw("bad headers"));

        let (_, url, listed) = start("1999-01-01", false).await;
        assert_eq!(
            exchange(&url, "tools/list", Value::Null, None, allow(), &listed).await,
            Err(Fault::Unavailable)
        );
        let (_, url, listed) = start("2025-06-18", true).await;
        assert_eq!(
            exchange(&url, "tools/list", Value::Null, None, allow(), &listed).await,
            Err(Fault::Unauthorized)
        );
    }

    #[tokio::test]
    async fn authorization_is_checked_after_the_handshake_before_sending() {
        let (mock, url, listed) = start("2025-06-18", false).await;
        let seen = Arc::clone(&mock);
        let authorize = async move {
            if seen.saw("POST notifications/initialized") && !seen.saw("POST tools/") {
                Err::<(), _>(Fault::Forbidden)
            } else {
                Err(Fault::Conflict)
            }
        };
        let params = json!({ "name": "echo", "arguments": { "text": "hi" } });
        assert_eq!(
            exchange(&url, "tools/call", params, None, authorize, &listed).await,
            Err(Fault::Forbidden)
        );
        assert_eq!(mock.take(), session(&[]));
    }

    #[tokio::test]
    async fn refused_requests_contact_nothing() {
        let (mock, url, listed) = start("2025-06-18", false).await;
        let unlisted = Listed::default();
        let secure = url.replacen("http://", "https://", 1);
        for (url, listed) in [(&url, &unlisted), (&secure, &unlisted), (&secure, &listed)] {
            assert_eq!(
                exchange(url, "tools/list", Value::Null, None, allow(), listed).await,
                Err(Fault::Invalid),
                "{url}"
            );
        }
        for (method, params) in [
            ("resources/list", Value::Null),
            ("initialize", json!({})),
            ("tools/call", json!([])),
            ("tools/list", json!("cursor")),
        ] {
            assert_eq!(
                exchange(&url, method, params, None, allow(), &listed).await,
                Err(Fault::Invalid),
                "{method}"
            );
        }
        assert!(mock.take().is_empty());
    }

    #[test]
    fn messages_are_classified_by_answer_id() {
        let outcome = |message: Value| match classify(message, REQUEST_ID) {
            Incoming::Answer(answer) => Some(answer),
            Incoming::Request { .. } | Incoming::Other => None,
        };
        assert_eq!(
            outcome(json!({ "jsonrpc": "2.0", "id": 2, "result": { "a": 1 } })),
            Some(Ok(json!({ "a": 1 })))
        );
        for other in [
            json!({ "jsonrpc": "2.0", "id": "2", "result": {} }),
            json!({ "jsonrpc": "2.0", "id": 3, "result": {} }),
            json!({ "jsonrpc": "2.0", "method": "notifications/message" }),
            json!([]),
        ] {
            assert_eq!(outcome(other), None);
        }
        assert_eq!(
            outcome(
                json!({ "jsonrpc": "2.0", "id": 2, "error": { "code": -32601, "message": "x" } })
            ),
            Some(Err(Fault::Invalid))
        );
        assert_eq!(
            outcome(
                json!({ "jsonrpc": "2.0", "id": 2, "error": { "code": -32603, "message": "x" } })
            ),
            Some(Err(Fault::Unavailable))
        );
        assert_eq!(
            outcome(json!({ "jsonrpc": "2.0", "id": 2, "result": "x" })),
            Some(Err(Fault::Unavailable))
        );
        assert!(matches!(
            classify(
                json!({ "jsonrpc": "2.0", "id": 9, "method": "ping" }),
                REQUEST_ID
            ),
            Incoming::Request { ping: true, .. }
        ));
    }
}
