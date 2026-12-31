//! One authenticated JSON request to Composio's fixed REST host.
//!
//! The key goes only into one header of requests to [`BASE`] (`x-api-key`
//! for a project key, `x-user-api-key` for a User API key), through the
//! pinned client of
//! [`oauth_client`](crate::mcp::transport::oauth_client): `https`, public
//! addresses only, never redirected, proxied, or retried. A body is at most
//! [`MAX_BODY_BYTES`]. Composio's error texts, URLs, and bodies are never
//! logged or returned.
//!
//! Faults: 401 and 403 are `Unauthorized` (the key is refused or lacks a
//! permission), 429 `Limited`; the client errors of [`REFUSALS`] stay a
//! [`Reply`] whose meaning the caller gives; everything else (redirects,
//! server errors, timeouts, oversized bodies) is `Unavailable`.

use std::borrow::Cow;
use std::time::Duration;

use reqwest::header::{ACCEPT, HeaderMap, HeaderName, HeaderValue};
use reqwest::{Method, StatusCode};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::Fault;
use crate::outbound::{MAX_BODY_BYTES, REQUEST_TIMEOUT};

/// Composio's production API. Projects of its separate EU region live on
/// another host, which is not supported.
pub(super) const BASE: &str = "https://backend.composio.dev";
/// Version prefix of every path, and the version this client was written to.
const VERSION: &str = "/api/v3.1";
/// Statuses that refuse this one request rather than the key or service.
const REFUSALS: [StatusCode; 6] = [
    StatusCode::BAD_REQUEST,
    StatusCode::NOT_FOUND,
    StatusCode::CONFLICT,
    StatusCode::GONE,
    StatusCode::PAYLOAD_TOO_LARGE,
    StatusCode::UNPROCESSABLE_ENTITY,
];

/// The headers `fields`, hidden from debug output. `Invalid` when a value
/// cannot be one.
pub(super) fn headers(fields: &[(&'static str, &str)]) -> Result<HeaderMap, Fault> {
    fields
        .iter()
        .map(|&(name, value)| {
            let mut value = HeaderValue::from_str(value).map_err(|_| Fault::Invalid)?;
            value.set_sensitive(true);
            Ok((HeaderName::from_static(name), value))
        })
        .collect()
}

/// A connection to one host with one key and its scope, if it needs one.
#[derive(Clone)]
pub(super) struct Wire {
    http: reqwest::Client,
    base: Cow<'static, str>,
    headers: HeaderMap,
}

/// A 2xx answer, or a refusal of this one request.
pub(super) struct Reply {
    pub status: StatusCode,
    body: Vec<u8>,
}

impl Reply {
    /// The JSON body of a 2xx answer; `refused` when Composio refused the
    /// request, `Unavailable` when the body is not what was expected.
    pub fn json<T: DeserializeOwned>(&self, refused: Fault) -> Result<T, Fault> {
        if !self.status.is_success() {
            return Err(refused);
        }
        serde_json::from_slice(&self.body).map_err(|_| Fault::Unavailable)
    }
}

impl Wire {
    /// Resolves and pins the host; nothing is sent. Every request carries
    /// `headers`.
    pub async fn open(base: Cow<'static, str>, headers: HeaderMap) -> Result<Self, Fault> {
        Ok(Self {
            http: http(&base).await?,
            base,
            headers,
        })
    }

    /// The same connection with `headers` instead of its own.
    pub fn under(self, headers: HeaderMap) -> Self {
        Self { headers, ..self }
    }

    pub async fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Reply, Fault> {
        let request = self.request(Method::GET, path).query(query);
        send(request).await
    }

    pub async fn post(&self, path: &str, body: &Value) -> Result<Reply, Fault> {
        self.post_within(path, body, REQUEST_TIMEOUT).await
    }

    pub async fn post_within(
        &self,
        path: &str,
        body: &Value,
        limit: Duration,
    ) -> Result<Reply, Fault> {
        let request = self.request(Method::POST, path).json(body).timeout(limit);
        send(request).await
    }

    pub async fn delete(&self, path: &str) -> Result<Reply, Fault> {
        send(self.request(Method::DELETE, path)).await
    }

    /// `path` is built only from constants and checked IDs.
    fn request(&self, method: Method, path: &str) -> reqwest::RequestBuilder {
        self.http
            .request(method, format!("{}{VERSION}{path}", self.base))
            .headers(self.headers.clone())
            .header(ACCEPT, "application/json")
    }
}

async fn http(base: &str) -> Result<reqwest::Client, Fault> {
    // Unit tests reach only a loopback mock, never [`BASE`].
    #[cfg(any(test, feature = "testing"))]
    if cfg!(test) || croffle_engine_core::testing::offline() {
        if !base.starts_with("http://127.0.0.1:") {
            return Err(Fault::Unavailable);
        }
        return crate::outbound::client();
    }
    crate::mcp::transport::oauth_client(base, &Default::default()).await
}

async fn send(request: reqwest::RequestBuilder) -> Result<Reply, Fault> {
    let mut response = request.send().await.map_err(|_| Fault::Unavailable)?;
    let status = response.status();
    match status {
        status if status.is_success() => {}
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => return Err(Fault::Unauthorized),
        StatusCode::TOO_MANY_REQUESTS => return Err(Fault::Limited),
        status if REFUSALS.contains(&status) => {
            return Ok(Reply {
                status,
                body: Vec::new(),
            });
        }
        _ => return Err(Fault::Unavailable),
    }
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
    Ok(Reply { status, body })
}
