//! MCP over Streamable HTTP to a server this node can reach.
//!
//! - The name `localhost` and the literal addresses `127.0.0.0/8` and `::1`
//!   are always allowed. `localhost` is never looked up: it means `127.0.0.1`,
//!   then `::1`.
//! - Any other URL must be one of the operator's exact URLs in
//!   `CROFFLE_NODE_MCP_ENDPOINTS`, compared after URL normalization (scheme
//!   and host case, default port). An unusable entry there matches nothing.
//! - The address that answered first serves the whole session, so a later DNS
//!   answer cannot move it.
//! - Requests carry no credentials, use no proxy, follow no redirect, and are
//!   never repeated; a broken event stream is not resumed.
//!
//! The caller bounds the time of every operation here. Dropping a [`Session`]
//! ends it on the server in the background, best effort.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::LazyLock;
use std::time::Duration;

use http_body_util::{BodyExt, Full, Limited};
use hyper::body::{Bytes, Incoming};
use hyper::client::conn::http1::{self, SendRequest};
use hyper::header::{self, HeaderMap, HeaderValue};
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use rustls::pki_types::ServerName;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::runtime::Handle;
use tokio::task::JoinSet;
use tokio::time::timeout;
use tokio_rustls::TlsConnector;
use url::{Host, Position, Url};

use super::Error;

#[cfg(test)]
mod tests;

const ENDPOINTS: &str = "CROFFLE_NODE_MCP_ENDPOINTS";
const SESSION: &str = "mcp-session-id";
const VERSION: &str = "mcp-protocol-version";

/// Longest endpoint URL.
const MAX_URL: usize = 1024;
/// Largest JSON body, and largest event of a stream.
const MAX_MESSAGE: usize = 1024 * 1024;
/// Most event stream bytes read for one request.
const MAX_STREAM: usize = 4 * MAX_MESSAGE;
/// Longest wait for one address of a server to accept the connection.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// Longest time spent on a message whose outcome does not matter: the answer
/// to a server's own request, and the end of a session.
const ASIDE_TIMEOUT: Duration = Duration::from_secs(5);

/// An initialized MCP session, good for one request.
pub(super) struct Session {
    peer: Peer,
}

impl Session {
    /// Checks `url` against this node's policy, connects, and completes the
    /// MCP handshake.
    pub(super) async fn open(url: &str) -> Result<Self, Error> {
        static LISTED: LazyLock<Vec<Url>> =
            LazyLock::new(|| listed(&std::env::var(ENDPOINTS).unwrap_or_default()));
        Self::connect(url, &LISTED).await
    }

    async fn connect(url: &str, listed: &[Url]) -> Result<Self, Error> {
        let url = allowed(url, listed)?;
        let (tcp, addr) = dial(&url).await?;
        // From here on, a failed handshake also ends the server's session.
        let mut session = Self {
            peer: Peer {
                url,
                addr,
                id: None,
                version: None,
            },
        };
        let reply = session
            .peer
            .send(tcp, Method::POST, encode(&super::initialize()))
            .await?;
        session.peer.id = session_id(reply.response.headers())?;
        let answer = super::result(session.peer.answer(reply).await?, 1)?;
        let version = super::VERSIONS
            .into_iter()
            .find(|version| answer["protocolVersion"] == *version)
            .ok_or(Error::Unavailable)?;
        session.peer.version = Some(version);
        session.peer.post(&super::initialized()).await?;
        Ok(session)
    }

    /// Sends one request and returns its raw result object.
    pub(super) async fn request(self, method: &str, params: Value) -> Result<Value, Error> {
        let reply = self.peer.post(&super::operation(method, params)).await?;
        super::result(self.peer.answer(reply).await?, 2)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if self.peer.id.is_none() {
            return;
        }
        if let Ok(runtime) = Handle::try_current() {
            let peer = self.peer.clone();
            runtime.spawn(async move {
                let end = peer.exchange(Method::DELETE, Bytes::new());
                let _ = timeout(ASIDE_TIMEOUT, end).await;
            });
        }
    }
}

/// The usable entries of the operator's comma-separated URL list.
fn listed(list: &str) -> Vec<Url> {
    list.split(',')
        .filter_map(|entry| endpoint(entry).ok())
        .collect()
}

/// Parses an absolute HTTP(S) URL that is nothing but an endpoint. What the
/// URL parser would silently drop or repair is refused.
fn endpoint(text: &str) -> Result<Url, Error> {
    let clean = text.len() <= MAX_URL
        && !text
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\\');
    let authority = text
        .split_once("://")
        .and_then(|(_, rest)| rest.split('/').next())
        .unwrap_or_default();
    if !clean || authority.is_empty() || authority.contains('@') {
        return Err(Error::Invalid);
    }
    let url = Url::parse(text).map_err(|_| Error::Invalid)?;
    let plain = matches!(url.scheme(), "http" | "https")
        && url.query().is_none()
        && url.fragment().is_none()
        && url.port() != Some(0);
    if plain { Ok(url) } else { Err(Error::Invalid) }
}

/// The endpoint in `text` if this node may call it.
fn allowed(text: &str, listed: &[Url]) -> Result<Url, Error> {
    let url = endpoint(text)?;
    let loopback = match url.host() {
        Some(Host::Domain(name)) => name == "localhost",
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => return Err(Error::Invalid),
    };
    if loopback || listed.contains(&url) {
        Ok(url)
    } else {
        Err(Error::Forbidden)
    }
}

/// Connects to the first address of the server that accepts.
async fn dial(url: &Url) -> Result<(TcpStream, SocketAddr), Error> {
    let port = url.port_or_known_default().ok_or(Error::Invalid)?;
    let addrs: Vec<SocketAddr> = match url.host().ok_or(Error::Invalid)? {
        Host::Ipv4(ip) => vec![(ip, port).into()],
        Host::Ipv6(ip) => vec![(ip, port).into()],
        Host::Domain("localhost") => vec![
            (Ipv4Addr::LOCALHOST, port).into(),
            (Ipv6Addr::LOCALHOST, port).into(),
        ],
        Host::Domain(name) => tokio::net::lookup_host((name, port))
            .await
            .map_err(|_| Error::Unavailable)?
            .collect(),
    };
    // Neither names one server; an unspecified address would even reach this
    // computer under a name that does not say so.
    let vague = |ip: IpAddr| ip.is_unspecified() || ip.is_multicast();
    if addrs.iter().any(|addr| vague(addr.ip().to_canonical())) {
        return Err(Error::Forbidden);
    }
    for addr in addrs {
        if let Ok(tcp) = connect(addr).await {
            return Ok((tcp, addr));
        }
    }
    Err(Error::Unavailable)
}

async fn connect(addr: SocketAddr) -> Result<TcpStream, Error> {
    timeout(CONNECT_TIMEOUT, TcpStream::connect(addr))
        .await
        .map_err(|_| Error::Unavailable)?
        .map_err(|_| Error::Unavailable)
}

/// The server's session ID, which the specification limits to visible ASCII.
fn session_id(headers: &HeaderMap) -> Result<Option<HeaderValue>, Error> {
    match headers.get(SESSION) {
        None => Ok(None),
        Some(id) if !id.is_empty() && id.as_bytes().iter().all(u8::is_ascii_graphic) => {
            Ok(Some(id.clone()))
        }
        Some(_) => Err(Error::Unavailable),
    }
}

fn encode(message: &Value) -> Bytes {
    message.to_string().into()
}

fn decode(raw: &[u8]) -> Result<Value, Error> {
    serde_json::from_slice(raw).map_err(|_| Error::Unavailable)
}

/// One server at its pinned address, with what the handshake settled.
#[derive(Clone)]
struct Peer {
    url: Url,
    addr: SocketAddr,
    id: Option<HeaderValue>,
    version: Option<&'static str>,
}

/// A successful response. The connection lives as long as this value.
struct Reply {
    response: Response<Incoming>,
    _sender: SendRequest<Full<Bytes>>,
    _driver: JoinSet<()>,
}

impl Peer {
    async fn post(&self, message: &Value) -> Result<Reply, Error> {
        self.exchange(Method::POST, encode(message)).await
    }

    /// Sends one request over its own connection, so a server that closes
    /// idle connections cannot fail it.
    async fn exchange(&self, method: Method, body: Bytes) -> Result<Reply, Error> {
        self.send(connect(self.addr).await?, method, body).await
    }

    async fn send(&self, tcp: TcpStream, method: Method, body: Bytes) -> Result<Reply, Error> {
        let request = self.head(method, body)?;
        if self.url.scheme() != "https" {
            return deliver(tcp, request).await;
        }
        let name = match self.url.host().ok_or(Error::Invalid)? {
            Host::Domain(name) => {
                ServerName::try_from(name.to_owned()).map_err(|_| Error::Invalid)?
            }
            Host::Ipv4(ip) => ServerName::from(IpAddr::V4(ip)),
            Host::Ipv6(ip) => ServerName::from(IpAddr::V6(ip)),
        };
        let config = crate::client::tls_config().map_err(|_| Error::Unavailable)?;
        let tls = TlsConnector::from(config)
            .connect(name, tcp)
            .await
            .map_err(|_| Error::Unavailable)?;
        deliver(tls, request).await
    }

    fn head(&self, method: Method, body: Bytes) -> Result<Request<Full<Bytes>>, Error> {
        let authority = &self.url[Position::BeforeHost..Position::AfterPort];
        let mut request = Request::builder()
            .uri(self.url.path())
            .header(header::HOST, authority);
        if method == Method::POST {
            request = request
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::ACCEPT, "application/json, text/event-stream");
        }
        if let Some(id) = &self.id {
            request = request.header(SESSION, id);
        }
        if let Some(version) = self.version {
            request = request.header(VERSION, version);
        }
        request
            .method(method)
            .body(Full::new(body))
            .map_err(|_| Error::Invalid)
    }

    /// Reads the JSON-RPC response from a JSON body or an event stream.
    async fn answer(&self, reply: Reply) -> Result<Value, Error> {
        // The connection's halves stay bound here until the body is read.
        let Reply {
            response,
            _sender,
            _driver,
        } = reply;
        let (head, body) = response.into_parts();
        let kind = head
            .headers
            .get(header::CONTENT_TYPE)
            .and_then(|kind| kind.to_str().ok())
            .and_then(|kind| kind.split(';').next())
            .unwrap_or_default()
            .trim();
        if kind.eq_ignore_ascii_case("application/json") {
            let body = Limited::new(body, MAX_MESSAGE)
                .collect()
                .await
                .map_err(|_| Error::Unavailable)?
                .to_bytes();
            self.sift(decode(&body)?).await.ok_or(Error::Unavailable)
        } else if kind.eq_ignore_ascii_case("text/event-stream") {
            self.stream(body).await
        } else {
            Err(Error::Unavailable)
        }
    }

    async fn stream(&self, mut body: Incoming) -> Result<Value, Error> {
        let mut events = Events::default();
        let mut read = 0;
        while let Some(frame) = body.frame().await {
            let Ok(chunk) = frame.map_err(|_| Error::Unavailable)?.into_data() else {
                continue;
            };
            read += chunk.len();
            if read > MAX_STREAM {
                return Err(Error::Unavailable);
            }
            let mut rest: &[u8] = &chunk;
            while let Some(data) = events.next(&mut rest)? {
                if let Some(answer) = self.sift(decode(&data)?).await {
                    return Ok(answer);
                }
            }
        }
        Err(Error::Unavailable)
    }

    /// The response in one received message or, as protocol version
    /// `2025-03-26` allows, batch. Notifications are skipped; of the server's
    /// own requests only `ping` is served.
    async fn sift(&self, received: Value) -> Option<Value> {
        let messages = match received {
            Value::Array(batch) => batch,
            single => vec![single],
        };
        for message in messages {
            let Some(method) = message.get("method") else {
                return Some(message);
            };
            let Some(id) = message.get("id") else {
                continue;
            };
            let reply = if method == "ping" {
                json!({"jsonrpc": "2.0", "id": id, "result": {}})
            } else {
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": {"code": -32601, "message": "Method not found"},
                })
            };
            let _ = timeout(ASIDE_TIMEOUT, self.post(&reply)).await;
        }
        None
    }
}

/// Performs one HTTP exchange up to the response head and judges its status.
async fn deliver<T>(io: T, request: Request<Full<Bytes>>) -> Result<Reply, Error>
where
    T: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (mut sender, connection) = http1::handshake(TokioIo::new(io))
        .await
        .map_err(|_| Error::Unavailable)?;
    let mut driver = JoinSet::new();
    driver.spawn(async move {
        // A broken connection also fails the request or body that needs it.
        let _ = connection.await;
    });
    let response = sender
        .send_request(request)
        .await
        .map_err(|_| Error::Unavailable)?;
    match response.status() {
        status if status.is_success() => Ok(Reply {
            response,
            _sender: sender,
            _driver: driver,
        }),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(Error::Unauthorized),
        StatusCode::TOO_MANY_REQUESTS => Err(Error::Limited),
        _ => Err(Error::Unavailable),
    }
}

/// An incremental reader of one server-sent event stream.
#[derive(Default)]
struct Events {
    line: Vec<u8>,
    data: Vec<u8>,
    /// The current event has a type other than `message`.
    foreign: bool,
    /// The last line ended in a carriage return, so a line feed right after
    /// it belongs to that line end.
    returned: bool,
}

impl Events {
    /// Reads on in `chunk` until a message event ends and returns its data,
    /// or `None` once the chunk is used up.
    fn next(&mut self, chunk: &mut &[u8]) -> Result<Option<Vec<u8>>, Error> {
        while let Some(&first) = chunk.first() {
            if std::mem::take(&mut self.returned) && first == b'\n' {
                *chunk = &chunk[1..];
                continue;
            }
            let end = chunk.iter().position(|byte| matches!(byte, b'\r' | b'\n'));
            let part = &chunk[..end.unwrap_or(chunk.len())];
            if self.line.len() + part.len() > MAX_MESSAGE {
                return Err(Error::Unavailable);
            }
            self.line.extend_from_slice(part);
            let Some(end) = end else {
                *chunk = &[];
                break;
            };
            self.returned = chunk[end] == b'\r';
            *chunk = &chunk[end + 1..];
            if self.line.is_empty() {
                let foreign = std::mem::take(&mut self.foreign);
                let mut data = std::mem::take(&mut self.data);
                // Every data line left a line feed; the last one is not data.
                data.pop();
                if !foreign && !data.is_empty() {
                    return Ok(Some(data));
                }
            } else {
                self.field()?;
                self.line.clear();
            }
        }
        Ok(None)
    }

    /// Takes in one complete `name: value` line.
    fn field(&mut self) -> Result<(), Error> {
        let line = self
            .line
            .strip_prefix(b"\xEF\xBB\xBF")
            .unwrap_or(&self.line);
        let mut parts = line.splitn(2, |byte| *byte == b':');
        let name = parts.next().unwrap_or_default();
        let value = parts.next().unwrap_or_default();
        let value = value.strip_prefix(b" ").unwrap_or(value);
        match name {
            b"data" => {
                if self.data.len() + value.len() > MAX_MESSAGE {
                    return Err(Error::Unavailable);
                }
                self.data.extend_from_slice(value);
                self.data.push(b'\n');
            }
            b"event" => self.foreign = !matches!(value, b"" | b"message"),
            _ => {}
        }
        Ok(())
    }
}
