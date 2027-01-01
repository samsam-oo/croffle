//! Shared outbound HTTP and WebSocket clients for the optional providers.
//!
//! Both use rustls with the AWS-LC provider and the bundled webpki roots, so
//! building them needs neither the network nor a system CA store. Requests
//! never follow redirects, ignore proxy settings, and are never retried,
//! not even by reqwest's protocol-level retry. Plain `http`/`ws` is
//! accepted only for loopback hosts, which the
//! tests use for mock providers.
//!
//! Errors are reduced to a [`Fault`]: provider bodies, URLs (which can hold
//! credentials), and transport error texts are never logged or returned.

use std::net::IpAddr;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use reqwest::StatusCode;
use reqwest::header::{self, AUTHORIZATION, HeaderMap, PROXY_AUTHORIZATION};
use reqwest::redirect::Policy;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::{Connector, MaybeTlsStream, WebSocketStream};
use url::Url;

use crate::Fault;

/// Default provider response cap; largest WebSocket message or frame.
pub const MAX_BODY_BYTES: usize = 1024 * 1024;
/// Time to establish a TCP and TLS connection or a WebSocket handshake.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Default time a whole request, body included, may take. A request may set
/// its own, for example for a long poll.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// A connected provider WebSocket session.
pub type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// Shared TLS configuration: AWS-LC, webpki roots, no client certificate.
static TLS: LazyLock<Option<rustls::ClientConfig>> = LazyLock::new(|| {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .ok()
        .map(|builder| builder.with_root_certificates(roots).with_no_client_auth())
});

fn tls() -> Result<rustls::ClientConfig, Fault> {
    TLS.clone().ok_or(Fault::Unavailable)
}

/// The engine's one outbound HTTP client: bounded timeouts, no redirects,
/// no proxy, no default headers. Clone it to share the connection pool.
pub fn client() -> Result<reqwest::Client, Fault> {
    builder()?.build().map_err(|_| Fault::Unavailable)
}

/// The settings of [`client`], for a client that needs its own on top, such
/// as the remote MCP transport's pinned resolver. Every setting here stays.
pub fn builder() -> Result<reqwest::ClientBuilder, Fault> {
    Ok(reqwest::Client::builder()
        .tls_backend_preconfigured(tls()?)
        .redirect(Policy::none())
        .retry(reqwest::retry::never())
        .no_proxy()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT))
}

/// Sends `request` once and parses its JSON body. A 2xx response with an
/// empty body is [`serde_json::Value::Null`].
///
/// 401 and 403 become `Unauthorized`, 429 `Limited`; every other status,
/// transport failure, timeout, body over [`MAX_BODY_BYTES`], or malformed
/// JSON is `Unavailable`. A URL that is neither `https` nor loopback `http`,
/// or Basic or proxy credentials (reqwest turns URL userinfo into Basic),
/// is `Invalid` and is not sent. Other `Authorization` values, such as
/// bearer tokens, are marked sensitive.
pub async fn json(request: reqwest::RequestBuilder) -> Result<serde_json::Value, Fault> {
    exchange(request, Fault::Unavailable).await
}

/// As [`json`], but status 400 is `Invalid`: the provider refused what the
/// body says, for a body composed by whoever gets the fault.
pub async fn composed(request: reqwest::RequestBuilder) -> Result<serde_json::Value, Fault> {
    exchange(request, Fault::Invalid).await
}

/// A bounded JSON request's failure, with body overflow kept distinct.
#[derive(Debug)]
pub enum JsonError {
    Fault(Fault),
    TooLarge,
}

impl From<Fault> for JsonError {
    fn from(fault: Fault) -> Self {
        Self::Fault(fault)
    }
}

impl From<JsonError> for Fault {
    fn from(error: JsonError) -> Self {
        match error {
            JsonError::Fault(fault) => fault,
            JsonError::TooLarge => Self::Unavailable,
        }
    }
}

/// As [`json`], with a caller-selected body cap and a distinct overflow error.
pub async fn json_bounded(
    request: reqwest::RequestBuilder,
    max: usize,
) -> Result<serde_json::Value, JsonError> {
    bounded_exchange(request, Fault::Unavailable, max).await
}

/// Sends `request` for [`json`]; status 400 becomes `refused`.
async fn exchange(
    request: reqwest::RequestBuilder,
    refused: Fault,
) -> Result<serde_json::Value, Fault> {
    bounded_exchange(request, refused, MAX_BODY_BYTES)
        .await
        .map_err(Fault::from)
}

async fn bounded_exchange(
    request: reqwest::RequestBuilder,
    refused: Fault,
    max: usize,
) -> Result<serde_json::Value, JsonError> {
    let (client, request) = request.build_split();
    let mut request = request.map_err(|_| Fault::Invalid)?;
    if !allowed(request.url(), "https", "http") || !guard_credentials(request.headers_mut()) {
        return Err(Fault::Invalid.into());
    }
    let mut response = client
        .execute(request)
        .await
        .map_err(|_| Fault::Unavailable)?;
    match response.status() {
        status if status.is_success() => {}
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => return Err(Fault::Unauthorized.into()),
        StatusCode::TOO_MANY_REQUESTS => return Err(Fault::Limited.into()),
        StatusCode::BAD_REQUEST => return Err(refused.into()),
        _ => return Err(Fault::Unavailable.into()),
    }
    if response
        .content_length()
        .is_some_and(|length| length > max as u64)
    {
        return Err(JsonError::TooLarge);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Fault::Unavailable)? {
        if chunk.len() > max - body.len() {
            return Err(JsonError::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    if body.is_empty() {
        return Ok(serde_json::Value::Null);
    }
    serde_json::from_slice(&body).map_err(|_| Fault::Unavailable.into())
}

/// Opens a WebSocket to `url`, `wss` or loopback `ws` only, within
/// [`CONNECT_TIMEOUT`]. Messages and frames are capped at
/// [`MAX_BODY_BYTES`]; a handshake redirect is a failure.
pub async fn connect(url: &str) -> Result<Ws, Fault> {
    let parsed = Url::parse(url).map_err(|_| Fault::Invalid)?;
    if !allowed(&parsed, "wss", "ws") {
        return Err(Fault::Invalid);
    }
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_BODY_BYTES))
        .max_frame_size(Some(MAX_BODY_BYTES));
    let connector = Connector::Rustls(Arc::new(tls()?));
    let connecting = tokio_tungstenite::connect_async_tls_with_config(
        parsed.as_str(),
        Some(config),
        true,
        Some(connector),
    );
    match tokio::time::timeout(CONNECT_TIMEOUT, connecting).await {
        Ok(Ok((socket, _))) => Ok(socket),
        Ok(Err(_)) | Err(_) => Err(Fault::Unavailable),
    }
}

/// Refuses Basic and proxy credentials; marks every other `Authorization`
/// value sensitive.
fn guard_credentials(headers: &mut HeaderMap) -> bool {
    if headers.contains_key(PROXY_AUTHORIZATION) {
        return false;
    }
    for value in headers.get_all(AUTHORIZATION) {
        let scheme = value.as_bytes().split(|byte| *byte == b' ').next();
        if scheme.is_some_and(|scheme| scheme.eq_ignore_ascii_case(b"basic")) {
            return false;
        }
    }
    if let header::Entry::Occupied(mut entry) = headers.entry(AUTHORIZATION) {
        for value in entry.iter_mut() {
            value.set_sensitive(true);
        }
    }
    true
}

/// `secure` URLs anywhere, `plain` ones only to loopback; never with
/// userinfo.
fn allowed(url: &Url, secure: &str, plain: &str) -> bool {
    if !url.username().is_empty() || url.password().is_some() || !url.has_host() {
        return false;
    }
    let scheme = url.scheme();
    scheme == secure || (scheme == plain && loopback(url))
}

fn loopback(url: &Url) -> bool {
    match url.host() {
        Some(url::Host::Ipv4(ip)) => IpAddr::V4(ip).is_loopback(),
        Some(url::Host::Ipv6(ip)) => IpAddr::V6(ip).is_loopback(),
        Some(url::Host::Domain(name)) => name.eq_ignore_ascii_case("localhost"),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).expect("test URL parses")
    }

    #[test]
    fn plain_schemes_only_reach_loopback() {
        for ok in [
            "https://api.example.com/x",
            "http://127.0.0.1:9/x",
            "http://[::1]:9/x",
            "http://localhost:9/x",
        ] {
            assert!(allowed(&url(ok), "https", "http"), "{ok}");
        }
        for bad in [
            "http://api.example.com/x",
            "http://192.0.2.1/x",
            "ftp://127.0.0.1/x",
            "https://user:pass@api.example.com/x",
            "wss://api.example.com/x",
        ] {
            assert!(!allowed(&url(bad), "https", "http"), "{bad}");
        }
        assert!(allowed(
            &url("wss://gateway.example.com/?v=10"),
            "wss",
            "ws"
        ));
        assert!(allowed(&url("ws://127.0.0.1:9/"), "wss", "ws"));
        assert!(!allowed(&url("ws://gateway.example.com/"), "wss", "ws"));
    }

    #[test]
    fn basic_and_proxy_credentials_are_refused() {
        let client = client().expect("outbound client");
        let headers = |request: reqwest::RequestBuilder| {
            request
                .build()
                .expect("test request builds")
                .headers()
                .clone()
        };
        let mut userinfo = headers(client.get("https://name@api.example.com/x"));
        assert!(!guard_credentials(&mut userinfo));
        let mut basic = headers(
            client
                .get("https://api.example.com/x")
                .basic_auth("a", Some("b")),
        );
        assert!(!guard_credentials(&mut basic));
        let mut proxy = headers(
            client
                .get("https://api.example.com/x")
                .header(PROXY_AUTHORIZATION, "x"),
        );
        assert!(!guard_credentials(&mut proxy));

        let mut bearer = headers(client.get("https://api.example.com/x").bearer_auth("t"));
        assert!(guard_credentials(&mut bearer));
        let value = bearer.get(AUTHORIZATION).expect("bearer kept");
        assert!(value.is_sensitive());
    }

    #[test]
    fn builds_without_network_or_system_roots() {
        assert!(client().is_ok());
    }
}
