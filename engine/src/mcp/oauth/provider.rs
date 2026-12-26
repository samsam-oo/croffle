//! The OAuth client side of an MCP server's authorization: Authorization
//! Code with PKCE (`S256`) for a public client, as the MCP authorization
//! specification (2025-11-25) describes it.
//!
//! [`start`] discovers the server's authorization server (see
//! [`discovery`]), obtains a client ID (the caller's, or one registered
//! dynamically per RFC 7591 as a public client with
//! `token_endpoint_auth_method` `none`), and builds the authorization URL
//! with `response_type=code`, the `state` given, an `S256` code challenge,
//! the RFC 8707 `resource`, and a scope. The [`Pending`] flow it returns
//! holds the code verifier and every endpoint the flow may use afterwards,
//! so nothing is discovered again: [`exchange`] sends the code and the
//! verifier, and [`refresh`] a [`Grant`]'s refresh token, only to the token
//! endpoint taken from the issuer's verified metadata, always with the same
//! client ID and `resource`.
//!
//! Every URL contacted or handed to the browser passes
//! [`oauth_endpoint`]; a URL the server supplied that the policy refuses is
//! [`Fault::Forbidden`]. Each contact uses its own pinned
//! [`oauth_client`] (no redirects, no proxy, no cookies, no credentials but
//! the form fields named here), [`REQUEST_TIMEOUT`], and bodies of at most
//! [`MAX_BODY_BYTES`] of `application/json`. Server error texts, bodies,
//! codes, and tokens are never logged or returned. A token request that
//! gives no tokens logs only its fault and whether there was an answer,
//! with its HTTP status: 200 is an answer this module does not accept.
//!
//! Faults: bad caller input (resource, redirect URI, state, client ID,
//! scope), or no client ID when the server offers no registration, is
//! `Invalid`; a refused server-supplied URL or address `Forbidden`; HTTP
//! 429 `Limited`; a token endpoint error `invalid_grant`,
//! `invalid_client`, `unauthorized_client`, or `invalid_scope`, or a
//! refresh without a refresh token, `Unauthorized`; everything else
//! (missing or malformed metadata, an issuer or resource mismatch, no
//! `S256`, other statuses, timeouts, malformed answers) `Unavailable`.

mod discovery;

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::header::{ACCEPT, CONTENT_TYPE};
use reqwest::{Response, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use url::Url;
use zeroize::{Zeroize, Zeroizing};

use crate::mcp::transport::{Listed, oauth_client, oauth_endpoint};
use crate::{Fault, guard};

/// Time for one request, body included.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
/// Time for the whole of [`start`], within the route's own budget.
const START_TIMEOUT: Duration = Duration::from_secs(45);
/// Largest JSON body read from a metadata, registration, or token endpoint.
const MAX_BODY_BYTES: usize = 128 * 1024;
/// Longest access or refresh token accepted.
const MAX_TOKEN_BYTES: usize = 8 * 1024;
/// Longest client ID accepted.
const MAX_CLIENT_ID_BYTES: usize = 512;
/// Longest scope accepted, separators included.
const MAX_SCOPE_BYTES: usize = 1024;
/// Longest redirect URI accepted.
const MAX_REDIRECT_BYTES: usize = 1024;
/// Shortest and longest `state` accepted.
const STATE_BYTES: std::ops::RangeInclusive<usize> = 16..=256;
/// Random bytes of a code verifier (43 base64url characters).
const VERIFIER_BYTES: usize = 32;
/// Longest lifetime taken from `expires_in`.
const MAX_EXPIRES_IN: u64 = 365 * 24 * 60 * 60;
/// Client name sent with a dynamic registration.
const CLIENT_NAME: &str = "croffle";
/// Token endpoint errors that mean the code, refresh token, or client is
/// no longer usable, so the user has to authorize again.
const REJECTIONS: [&str; 4] = [
    "invalid_grant",
    "invalid_client",
    "unauthorized_client",
    "invalid_scope",
];
const JSON: &str = "application/json";

/// One authorization in progress, from [`start`] until [`exchange`].
/// Holds the PKCE code verifier: store it only sealed.
#[derive(Serialize, Deserialize)]
pub(crate) struct Pending {
    /// The authorization server's issuer identifier, exactly as its
    /// metadata states it.
    pub issuer: String,
    /// Whether the server promised an `iss` in its authorization response
    /// (RFC 9207).
    iss_required: bool,
    token_endpoint: String,
    client_id: String,
    redirect_uri: String,
    resource: String,
    verifier: String,
}

impl Pending {
    /// Whether the callback's `iss` parameter (RFC 9207) fits this flow:
    /// equal to [`Pending::issuer`], or absent when the server never
    /// promised one. A mismatch means the response came from another
    /// authorization server (a mix-up) and the code must not be exchanged.
    pub(crate) fn issuer_matches(&self, iss: Option<&str>) -> bool {
        match iss {
            Some(iss) => iss == self.issuer,
            None => !self.iss_required,
        }
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.verifier.zeroize();
    }
}

/// Tokens for one MCP server, with what refreshing them needs. Store it
/// only sealed.
#[derive(Serialize, Deserialize)]
pub(crate) struct Grant {
    pub access_token: String,
    pub refresh_token: Option<String>,
    /// When the access token expires, in Unix seconds; `None` when the
    /// server did not say.
    pub expires_at: Option<i64>,
    issuer: String,
    token_endpoint: String,
    client_id: String,
    resource: String,
}

impl Drop for Grant {
    fn drop(&mut self) {
        self.access_token.zeroize();
        if let Some(token) = &mut self.refresh_token {
            token.zeroize();
        }
    }
}

/// Starts an authorization for the MCP server `resource`. Returns the
/// flow to keep and the URL to open in the user's browser.
///
/// `redirect_uri` is the engine's callback (`https`, or `http` to
/// `localhost` or a loopback IP), `state` the flow's one-time value (16 to
/// 256 URL-safe characters). Without `client_id` the client registers
/// itself; `scope` (space-separated) replaces the discovered one.
pub(crate) async fn start(
    resource: &str,
    redirect_uri: &str,
    state: &str,
    client_id: Option<&str>,
    scope: Option<&str>,
    listed: &Listed,
) -> Result<(Pending, String), Fault> {
    let redirect_uri = callback(redirect_uri)?;
    if !STATE_BYTES.contains(&state.len()) || !state.bytes().all(unreserved) {
        return Err(Fault::Invalid);
    }
    let client_id = client_id
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(|id| checked_client_id(id).ok_or(Fault::Invalid))
        .transpose()?;
    let scope = scope
        .and_then(|scope| normalized_scope(scope.split_ascii_whitespace()).transpose())
        .transpose()?;
    let target = oauth_endpoint(resource, listed)?;
    let (found, client_id) = tokio::time::timeout(START_TIMEOUT, async {
        let found = discovery::discover(&target, listed).await?;
        let client_id = match client_id {
            Some(id) => id.to_owned(),
            None => {
                let endpoint = found.server.registration_endpoint.as_deref();
                let scope = scope.as_deref().or(found.scope.as_deref());
                register(
                    endpoint.ok_or(Fault::Invalid)?,
                    &redirect_uri,
                    scope,
                    listed,
                )
                .await?
            }
        };
        Ok::<_, Fault>((found, client_id))
    })
    .await
    .map_err(|_| Fault::Unavailable)??;
    let scope = scope.or(found.scope);
    let mut verifier = Zeroizing::new([0u8; VERIFIER_BYTES]);
    getrandom::fill(&mut verifier[..]).map_err(|_| Fault::Unavailable)?;
    let pending = Pending {
        issuer: found.server.issuer,
        iss_required: found.server.iss_required,
        token_endpoint: found.server.token_endpoint,
        client_id,
        redirect_uri,
        resource: found.resource,
        verifier: URL_SAFE_NO_PAD.encode(&verifier[..]),
    };
    let url = authorization_url(
        found.server.authorization_endpoint,
        &pending,
        state,
        scope.as_deref(),
    );
    Ok((pending, url))
}

/// Exchanges the authorization `code` of `pending` for a grant.
pub(crate) async fn exchange(
    pending: &Pending,
    code: &str,
    listed: &Listed,
) -> Result<Grant, Fault> {
    if !opaque(code) {
        return Err(Fault::Invalid);
    }
    let form = [
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", pending.redirect_uri.as_str()),
        ("client_id", pending.client_id.as_str()),
        ("code_verifier", pending.verifier.as_str()),
        ("resource", pending.resource.as_str()),
    ];
    let tokens = token(&pending.token_endpoint, &form, listed).await?;
    Ok(tokens.into_grant(
        None,
        &pending.issuer,
        &pending.token_endpoint,
        &pending.client_id,
        &pending.resource,
        now(),
    ))
}

/// Refreshes `grant` at the token endpoint that issued it. A server that
/// rotates refresh tokens answers a new one; one that does not, none, and
/// the old one stays. `Unauthorized` when there is no refresh token or the
/// server refuses it.
pub(crate) async fn refresh(grant: &Grant, listed: &Listed) -> Result<Grant, Fault> {
    let Some(refresh_token) = grant.refresh_token.as_deref() else {
        return Err(Fault::Unauthorized);
    };
    let form = [
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
        ("client_id", grant.client_id.as_str()),
        ("resource", grant.resource.as_str()),
    ];
    let tokens = token(&grant.token_endpoint, &form, listed).await?;
    Ok(tokens.into_grant(
        Some(refresh_token),
        &grant.issuer,
        &grant.token_endpoint,
        &grant.client_id,
        &grant.resource,
        now(),
    ))
}

/// The authorization request URL of `pending` at `endpoint`.
fn authorization_url(
    mut endpoint: Url,
    pending: &Pending,
    state: &str,
    scope: Option<&str>,
) -> String {
    let digest: [u8; 32] = Sha256::digest(pending.verifier.as_bytes()).into();
    let challenge = URL_SAFE_NO_PAD.encode(digest);
    {
        let mut query = endpoint.query_pairs_mut();
        query
            .append_pair("response_type", "code")
            .append_pair("client_id", &pending.client_id)
            .append_pair("redirect_uri", &pending.redirect_uri)
            .append_pair("state", state)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("resource", &pending.resource);
        if let Some(scope) = scope {
            query.append_pair("scope", scope);
        }
    }
    endpoint.into()
}

/// Registers a public client for `redirect_uri` at `endpoint` (RFC 7591)
/// and returns its client ID. A client secret in the answer is dropped.
async fn register(
    endpoint: &str,
    redirect_uri: &str,
    scope: Option<&str>,
    listed: &Listed,
) -> Result<String, Fault> {
    #[derive(Deserialize)]
    struct Registered {
        client_id: String,
        token_endpoint_auth_method: Option<String>,
        redirect_uris: Option<Vec<String>>,
    }

    let url = remote(endpoint, listed)?;
    let mut metadata = json!({
        "client_name": CLIENT_NAME,
        "redirect_uris": [redirect_uri],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
    });
    if let Some(scope) = scope {
        metadata["scope"] = Value::from(scope);
    }
    let response = client(&url, listed)
        .await?
        .post(url.as_str())
        .header(ACCEPT, JSON)
        .json(&metadata)
        .timeout(REQUEST_TIMEOUT)
        .send()
        .await
        .map_err(|_| Fault::Unavailable)?;
    match response.status() {
        StatusCode::OK | StatusCode::CREATED => {}
        StatusCode::TOO_MANY_REQUESTS => return Err(Fault::Limited),
        _ => return Err(Fault::Unavailable),
    }
    let body = json_body(response).await?;
    let registered: Registered = serde_json::from_slice(&body).map_err(|_| Fault::Unavailable)?;
    if registered
        .token_endpoint_auth_method
        .is_some_and(|method| method != "none")
        || registered
            .redirect_uris
            .is_some_and(|uris| !uris.iter().any(|uri| uri == redirect_uri))
    {
        return Err(Fault::Unavailable);
    }
    checked_client_id(&registered.client_id)
        .map(str::to_owned)
        .ok_or(Fault::Unavailable)
}

/// A successful token endpoint answer, wiped when dropped.
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
struct Tokens {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<u64>,
}

impl Drop for Tokens {
    fn drop(&mut self) {
        self.access_token.zeroize();
        if let Some(token) = &mut self.refresh_token {
            token.zeroize();
        }
    }
}

impl Tokens {
    /// The grant these tokens make at `now`; `previous` is the refresh
    /// token kept when the server sent none.
    fn into_grant(
        mut self,
        previous: Option<&str>,
        issuer: &str,
        token_endpoint: &str,
        client_id: &str,
        resource: &str,
        now: i64,
    ) -> Grant {
        Grant {
            access_token: std::mem::take(&mut self.access_token),
            refresh_token: self
                .refresh_token
                .take()
                .or_else(|| previous.map(str::to_owned)),
            expires_at: self.expires_in.map(|seconds| {
                now.saturating_add(i64::try_from(seconds.min(MAX_EXPIRES_IN)).unwrap_or(0))
            }),
            issuer: issuer.to_owned(),
            token_endpoint: token_endpoint.to_owned(),
            client_id: client_id.to_owned(),
            resource: resource.to_owned(),
        }
    }
}

/// POSTs `form` to the token endpoint `endpoint` and reads its answer.
async fn token(endpoint: &str, form: &[(&str, &str)], listed: &Listed) -> Result<Tokens, Fault> {
    let sent = async {
        let url = remote(endpoint, listed)?;
        client(&url, listed)
            .await?
            .post(url.as_str())
            .header(ACCEPT, JSON)
            .form(form)
            .timeout(REQUEST_TIMEOUT)
            .send()
            .await
            .map_err(|_| Fault::Unavailable)
    };
    let response = sent.await.inspect_err(|fault| {
        tracing::warn!(
            error = fault.code(),
            "MCP OAuth token request got no answer"
        );
    })?;
    let status = response.status();
    let answer = match status {
        StatusCode::OK => json_body(response).await.and_then(|body| tokens(&body)),
        StatusCode::BAD_REQUEST | StatusCode::UNAUTHORIZED => json_body(response)
            .await
            .and_then(|body| Err(rejection(&body))),
        StatusCode::TOO_MANY_REQUESTS => Err(Fault::Limited),
        _ => Err(Fault::Unavailable),
    };
    if let Err(fault) = &answer {
        tracing::warn!(
            http.status = status.as_u16(),
            error = fault.code(),
            "MCP OAuth token endpoint gave no usable tokens"
        );
    }
    answer
}

/// Parses a token endpoint answer: a `Bearer` access token and an optional
/// refresh token, both [`opaque`], and an optional `expires_in` (a
/// non-negative integer, or one as a string).
fn tokens(body: &[u8]) -> Result<Tokens, Fault> {
    #[derive(Deserialize)]
    struct Answer {
        access_token: String,
        token_type: String,
        refresh_token: Option<String>,
        expires_in: Option<Value>,
    }

    let Answer {
        access_token,
        token_type,
        refresh_token,
        expires_in,
    } = serde_json::from_slice(body).map_err(|_| Fault::Unavailable)?;
    let mut tokens = Tokens {
        access_token,
        refresh_token,
        expires_in: None,
    };
    tokens.expires_in = match expires_in {
        None | Some(Value::Null) => None,
        Some(Value::Number(number)) => Some(number.as_u64().ok_or(Fault::Unavailable)?),
        Some(Value::String(text))
            if !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) =>
        {
            Some(text.parse().map_err(|_| Fault::Unavailable)?)
        }
        Some(_) => return Err(Fault::Unavailable),
    };
    if !token_type.eq_ignore_ascii_case("bearer")
        || !opaque(&tokens.access_token)
        || !tokens.refresh_token.as_deref().is_none_or(opaque)
    {
        return Err(Fault::Unavailable);
    }
    Ok(tokens)
}

/// The fault of a token endpoint error answer: `Unauthorized` for the
/// errors in [`REJECTIONS`], `Unavailable` for anything else.
fn rejection(body: &[u8]) -> Fault {
    #[derive(Deserialize)]
    struct Error {
        error: String,
    }

    match serde_json::from_slice::<Error>(body) {
        Ok(error) if REJECTIONS.contains(&error.error.as_str()) => Fault::Unauthorized,
        _ => Fault::Unavailable,
    }
}

/// Whether `value` is a usable code or token: 1 to [`MAX_TOKEN_BYTES`]
/// visible ASCII characters, RFC 6749's `VSCHAR` without the space. RFC
/// 6750's narrower `b64token` would refuse access tokens that servers do
/// issue, such as the `user:grant:secret` of Cloudflare's OAuth provider.
fn opaque(value: &str) -> bool {
    !value.is_empty() && value.len() <= MAX_TOKEN_BYTES && value.bytes().all(visible)
}

/// The engine's callback URL: at most [`MAX_REDIRECT_BYTES`], `https`, or
/// `http` to `localhost` or a loopback IP, without user info, query, or
/// fragment. Returned as the exact string given, which is what the
/// authorization and token requests must repeat.
fn callback(redirect_uri: &str) -> Result<String, Fault> {
    let url = Url::parse(redirect_uri).map_err(|_| Fault::Invalid)?;
    let loopback = match url.host() {
        Some(url::Host::Domain(name)) => name.eq_ignore_ascii_case("localhost"),
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    };
    let secure = url.scheme() == "https" && url.host().is_some();
    if redirect_uri.len() > MAX_REDIRECT_BYTES
        || !(secure || (url.scheme() == "http" && loopback))
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !redirect_uri.bytes().all(visible)
    {
        return Err(Fault::Invalid);
    }
    Ok(redirect_uri.to_owned())
}

/// `id` when it is a usable client ID: 1 to [`MAX_CLIENT_ID_BYTES`]
/// visible ASCII characters that [`guard::check`] passes, so a pasted
/// credential never reaches a server or the authorization URL.
fn checked_client_id(id: &str) -> Option<&str> {
    (!id.is_empty()
        && id.len() <= MAX_CLIENT_ID_BYTES
        && id.bytes().all(visible)
        && guard::check(id).is_ok())
    .then_some(id)
}

/// `scopes` joined by single spaces: `None` when there are none,
/// `Invalid` when one is not an RFC 6749 scope token, the result is
/// longer than [`MAX_SCOPE_BYTES`], or [`guard::check`] refuses it.
fn normalized_scope<'a>(
    scopes: impl IntoIterator<Item = &'a str>,
) -> Result<Option<String>, Fault> {
    let mut joined = String::new();
    for scope in scopes {
        let valid = !scope.is_empty()
            && scope
                .bytes()
                .all(|b| b == 0x21 || (0x23..=0x5b).contains(&b) || (0x5d..=0x7e).contains(&b));
        if !valid {
            return Err(Fault::Invalid);
        }
        if !joined.is_empty() {
            joined.push(' ');
        }
        joined.push_str(scope);
        if joined.len() > MAX_SCOPE_BYTES {
            return Err(Fault::Invalid);
        }
    }
    guard::check(&joined)?;
    Ok((!joined.is_empty()).then_some(joined))
}

/// A URL a server supplied, under [`oauth_endpoint`]'s policy; a refused
/// one is `Forbidden` rather than `Invalid`, since the caller did not
/// choose it.
fn remote(url: &str, listed: &Listed) -> Result<Url, Fault> {
    oauth_endpoint(url, listed).map_err(supplied)
}

/// The pinned client for exactly `url`.
async fn client(url: &Url, listed: &Listed) -> Result<reqwest::Client, Fault> {
    oauth_client(url.as_str(), listed).await.map_err(supplied)
}

fn supplied(fault: Fault) -> Fault {
    match fault {
        Fault::Invalid => Fault::Forbidden,
        fault => fault,
    }
}

/// The body of `response`, which must be `application/json`, at most
/// [`MAX_BODY_BYTES`]. Wiped when dropped, since it can hold tokens.
async fn json_body(mut response: Response) -> Result<Zeroizing<Vec<u8>>, Fault> {
    let json = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|value| value.trim().eq_ignore_ascii_case(JSON));
    if !json
        || response
            .content_length()
            .is_some_and(|length| length > MAX_BODY_BYTES as u64)
    {
        return Err(Fault::Unavailable);
    }
    let mut body = Zeroizing::new(Vec::new());
    while let Some(chunk) = response.chunk().await.map_err(|_| Fault::Unavailable)? {
        if body.len() + chunk.len() > MAX_BODY_BYTES {
            return Err(Fault::Unavailable);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// RFC 3986 unreserved: what a `state` may hold.
fn unreserved(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"-._~".contains(&byte)
}

/// Visible ASCII, no space.
fn visible(byte: u8) -> bool {
    (0x21..=0x7e).contains(&byte)
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending(verifier: &str, iss_required: bool) -> Pending {
        Pending {
            issuer: "https://auth.example.com".to_owned(),
            iss_required,
            token_endpoint: "https://auth.example.com/token".to_owned(),
            client_id: "client 1".to_owned(),
            redirect_uri: "https://engine.example.com/api/mcp/oauth/callback".to_owned(),
            resource: "https://mcp.example.com/mcp".to_owned(),
            verifier: verifier.to_owned(),
        }
    }

    fn query(url: &str) -> Vec<(String, String)> {
        Url::parse(url)
            .map(|url| url.query_pairs().into_owned().collect())
            .unwrap_or_default()
    }

    #[test]
    fn authorization_url_carries_the_s256_challenge_and_resource() {
        // RFC 7636 Appendix B.
        let pending = pending("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk", false);
        let endpoint = Url::parse("https://auth.example.com/authorize").ok();
        let url = authorization_url(
            endpoint.expect("endpoint"),
            &pending,
            "s".repeat(16).as_str(),
            Some("a b"),
        );
        assert!(url.starts_with("https://auth.example.com/authorize?"));
        let pairs = query(&url);
        let expected = [
            ("response_type", "code"),
            ("client_id", "client 1"),
            (
                "redirect_uri",
                "https://engine.example.com/api/mcp/oauth/callback",
            ),
            ("state", "ssssssssssssssss"),
            (
                "code_challenge",
                "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM",
            ),
            ("code_challenge_method", "S256"),
            ("resource", "https://mcp.example.com/mcp"),
            ("scope", "a b"),
        ];
        let expected: Vec<(String, String)> = expected
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        assert_eq!(pairs, expected);
        assert!(
            !url.contains("dBjftJeZ4CVP"),
            "the verifier never leaves the engine"
        );
    }

    #[test]
    fn authorization_url_omits_an_absent_scope() {
        let pending = pending("v", false);
        let endpoint = Url::parse("https://auth.example.com/authorize").ok();
        let url = authorization_url(endpoint.expect("endpoint"), &pending, "state", None);
        assert!(query(&url).iter().all(|(name, _)| name != "scope"));
    }

    #[test]
    fn iss_must_match_the_issuer_and_is_required_when_promised() {
        let optional = pending("v", false);
        assert!(optional.issuer_matches(None));
        assert!(optional.issuer_matches(Some("https://auth.example.com")));
        assert!(!optional.issuer_matches(Some("https://auth.example.com/")));
        assert!(!optional.issuer_matches(Some("https://evil.example.com")));
        let required = pending("v", true);
        assert!(!required.issuer_matches(None));
        assert!(required.issuer_matches(Some("https://auth.example.com")));
    }

    #[test]
    fn token_answers_are_parsed_strictly() {
        let ok = tokens(
            br#"{"access_token":"a.b-c_d~e+f/g==","token_type":"Bearer","expires_in":3600,"refresh_token":"r1","extra":1}"#,
        );
        assert_eq!(
            ok,
            Ok(Tokens {
                access_token: "a.b-c_d~e+f/g==".to_owned(),
                refresh_token: Some("r1".to_owned()),
                expires_in: Some(3600),
            })
        );
        // The answer of Cloudflare's OAuth provider for Workers.
        let colons = tokens(
            br#"{"access_token":"user:grant:Secret1","token_type":"bearer","expires_in":3600,"scope":"default","resource":"https://mcp.example.com/mcp","refresh_token":"user:grant:Secret2"}"#,
        );
        assert_eq!(
            colons,
            Ok(Tokens {
                access_token: "user:grant:Secret1".to_owned(),
                refresh_token: Some("user:grant:Secret2".to_owned()),
                expires_in: Some(3600),
            })
        );
        let text = tokens(br#"{"access_token":"a","token_type":"bearer","expires_in":"60"}"#);
        assert_eq!(text.map(|tokens| tokens.expires_in), Ok(Some(60)));
        let bare = tokens(br#"{"access_token":"a","token_type":"bearer","expires_in":null}"#);
        assert_eq!(
            bare,
            Ok(Tokens {
                access_token: "a".to_owned(),
                refresh_token: None,
                expires_in: None,
            })
        );
        for body in [
            r#"{"token_type":"bearer"}"#,
            r#"{"access_token":"a"}"#,
            r#"{"access_token":"a","token_type":"mac"}"#,
            r#"{"access_token":"","token_type":"bearer"}"#,
            r#"{"access_token":"a b","token_type":"bearer"}"#,
            r#"{"access_token":"a\r\nX-Injected: 1","token_type":"bearer"}"#,
            r#"{"access_token":"é","token_type":"bearer"}"#,
            r#"{"access_token":"a","token_type":"bearer","refresh_token":""}"#,
            r#"{"access_token":"a","token_type":"bearer","refresh_token":"r\n"}"#,
            r#"{"access_token":"a","token_type":"bearer","expires_in":-1}"#,
            r#"{"access_token":"a","token_type":"bearer","expires_in":1.5}"#,
            r#"{"access_token":"a","token_type":"bearer","expires_in":"1h"}"#,
            r#"{"access_token":"a","token_type":"bearer","expires_in":true}"#,
            r#"{"access_token":1,"token_type":"bearer"}"#,
            "[]",
            "",
        ] {
            assert_eq!(tokens(body.as_bytes()), Err(Fault::Unavailable), "{body}");
        }
        let long = format!(
            r#"{{"access_token":"{}","token_type":"bearer"}}"#,
            "a".repeat(MAX_TOKEN_BYTES + 1)
        );
        assert_eq!(tokens(long.as_bytes()), Err(Fault::Unavailable));
    }

    #[test]
    fn a_grant_keeps_the_old_refresh_token_unless_rotated() {
        let answer = |refresh_token: Option<&str>, expires_in| Tokens {
            access_token: "new".to_owned(),
            refresh_token: refresh_token.map(str::to_owned),
            expires_in,
        };
        let kept = answer(None, Some(60)).into_grant(Some("old"), "i", "t", "c", "r", 1_000);
        assert_eq!(kept.refresh_token.as_deref(), Some("old"));
        assert_eq!(kept.expires_at, Some(1_060));
        let rotated = answer(Some("next"), None).into_grant(Some("old"), "i", "t", "c", "r", 1_000);
        assert_eq!(rotated.refresh_token.as_deref(), Some("next"));
        assert_eq!(rotated.expires_at, None);
        let first = answer(None, Some(u64::MAX)).into_grant(None, "i", "t", "c", "r", 1_000);
        assert_eq!(first.refresh_token, None);
        assert_eq!(first.expires_at, Some(1_000 + 365 * 24 * 60 * 60));
    }

    #[test]
    fn only_unusable_grants_are_rejections() {
        for error in REJECTIONS {
            let body = format!(r#"{{"error":"{error}","error_description":"x"}}"#);
            assert_eq!(rejection(body.as_bytes()), Fault::Unauthorized);
        }
        for body in [
            r#"{"error":"invalid_request"}"#,
            r#"{"error":"server_error"}"#,
            r#"{"error":1}"#,
            "not json",
        ] {
            assert_eq!(rejection(body.as_bytes()), Fault::Unavailable);
        }
    }

    #[test]
    fn redirect_uris_are_https_or_loopback_http() {
        for uri in [
            "https://engine.example.com/api/mcp/oauth/callback",
            "http://localhost:8080/api/mcp/oauth/callback",
            "http://127.0.0.1:8080/api/mcp/oauth/callback",
            "http://[::1]:8080/api/mcp/oauth/callback",
        ] {
            assert_eq!(callback(uri).as_deref(), Ok(uri));
        }
        for uri in [
            "http://engine.example.com/api/mcp/oauth/callback",
            "http://192.168.1.2/api/mcp/oauth/callback",
            "https://user@engine.example.com/callback",
            "https://engine.example.com/callback?x=1",
            "https://engine.example.com/callback#x",
            "ftp://engine.example.com/callback",
            "/api/mcp/oauth/callback",
            "",
        ] {
            assert_eq!(callback(uri), Err(Fault::Invalid), "{uri}");
        }
        let long = format!(
            "https://engine.example.com/{}",
            "a".repeat(MAX_REDIRECT_BYTES)
        );
        assert_eq!(callback(&long), Err(Fault::Invalid));
    }

    #[test]
    fn scopes_are_scope_tokens_joined_by_one_space() {
        assert_eq!(
            normalized_scope(" read  write\tadmin:x ".split_ascii_whitespace()),
            Ok(Some("read write admin:x".to_owned()))
        );
        assert_eq!(normalized_scope("  ".split_ascii_whitespace()), Ok(None));
        for scope in ["a\"b", "a\\b", "é", "a\u{7f}"] {
            assert_eq!(normalized_scope([scope]), Err(Fault::Invalid), "{scope}");
        }
        let many = vec!["s"; MAX_SCOPE_BYTES / 2 + 1];
        assert_eq!(normalized_scope(many), Err(Fault::Invalid));
        let key = credential();
        assert_eq!(normalized_scope(["read", &key]), Err(Fault::Invalid));
        assert_eq!(
            normalized_scope(["https://api.example.com/auth/files.read", "openid"]),
            Ok(Some(
                "https://api.example.com/auth/files.read openid".to_owned()
            ))
        );
    }

    /// A credential-shaped string the guard refuses, built so the source
    /// holds no literal key.
    fn credential() -> String {
        format!("{}{}", "AKIA", "ABCDEFGH23456789")
    }

    #[tokio::test]
    async fn pasted_credentials_are_refused_before_any_contact() {
        let key = credential();
        let redirect = "https://engine.example.com/api/mcp/oauth/callback";
        let state = "s".repeat(43);
        // `.invalid` never resolves: reaching discovery would be
        // `Unavailable` or `Forbidden`, not `Invalid`.
        let resource = "https://mcp.example.invalid/mcp";
        let listed = Listed::default();
        let by_id = start(resource, redirect, &state, Some(&key), None, &listed).await;
        assert_eq!(by_id.map(drop).err(), Some(Fault::Invalid));
        let scope = format!("read {key}");
        let by_scope = start(resource, redirect, &state, None, Some(&scope), &listed).await;
        assert_eq!(by_scope.map(drop).err(), Some(Fault::Invalid));
    }

    #[test]
    fn client_ids_are_visible_ascii() {
        assert_eq!(checked_client_id("abc-123"), Some("abc-123"));
        assert_eq!(
            checked_client_id("https://app.example.com/client.json"),
            Some("https://app.example.com/client.json")
        );
        for id in ["", "a b", "a\nb", "é"] {
            assert_eq!(checked_client_id(id), None, "{id:?}");
        }
        assert_eq!(
            checked_client_id(&"a".repeat(MAX_CLIENT_ID_BYTES + 1)),
            None
        );
        assert_eq!(checked_client_id(&credential()), None);
    }
}
