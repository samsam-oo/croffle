//! Finding an MCP server's authorization server, in this order:
//!
//! 1. An unauthenticated `GET` of the MCP endpoint with
//!    `Accept: text/event-stream` (a safe request, so nothing happens on
//!    the server; its body is never read). A `401` whose first `Bearer`
//!    challenge (RFC 9110, RFC 6750) names `resource_metadata` (RFC 9728
//!    §5.1) points to the protected resource metadata, and its `scope`
//!    becomes the default scope. Any other answer, or none, moves on.
//! 2. Without such a URL, the protected resource metadata at the
//!    endpoint's path (`/.well-known/oauth-protected-resource/<path>`),
//!    then at the root (`/.well-known/oauth-protected-resource`).
//! 3. The authorization server metadata of the first of its
//!    `authorization_servers`: RFC 8414 with path insertion, then OpenID
//!    Connect discovery with path insertion, then appended to the issuer's
//!    path (for an issuer without a path, RFC 8414 then OpenID Connect).
//!
//! A candidate answering 4xx other than 429 is absent there and the next
//! is tried; the first document found must be valid, or discovery fails.
//! A URL from the challenge is the only one tried.
//!
//! The resource metadata's `resource` must be the endpoint itself or a
//! path-segment prefix of it on the same origin; it becomes the RFC 8707
//! `resource` of every request, so a token is only ever asked for this
//! server. The authorization server metadata's `issuer` must be the
//! issuer it was fetched for (RFC 8414 §3.3) and must offer `S256`, so a
//! document cannot route the flow to another server's endpoints.

use std::time::Duration;

use reqwest::StatusCode;
use reqwest::header::{ACCEPT, WWW_AUTHENTICATE};
use serde::Deserialize;
use url::Url;
use zeroize::Zeroizing;

use super::{JSON, Listed, REQUEST_TIMEOUT, client, json_body, normalized_scope, remote};
use crate::Fault;

/// Time for the probe's answer headers.
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);
/// Longest `WWW-Authenticate` value parsed.
const MAX_CHALLENGE_BYTES: usize = 8 * 1024;
/// Longest `resource` accepted.
const MAX_RESOURCE_BYTES: usize = 1024;
const PROTECTED_RESOURCE: &str = "/.well-known/oauth-protected-resource";
const AUTHORIZATION_SERVER: &str = "/.well-known/oauth-authorization-server";
const OPENID: &str = "/.well-known/openid-configuration";

/// What [`discover`] found for one MCP endpoint.
pub(super) struct Found {
    /// The RFC 8707 resource: the metadata's `resource`, as stated.
    pub(super) resource: String,
    /// The challenge's scope, else the resource's `scopes_supported`.
    pub(super) scope: Option<String>,
    pub(super) server: Server,
}

/// A verified authorization server.
pub(super) struct Server {
    /// The issuer, exactly as its metadata states it.
    pub(super) issuer: String,
    /// `authorization_response_iss_parameter_supported` (RFC 9207).
    pub(super) iss_required: bool,
    pub(super) authorization_endpoint: Url,
    pub(super) token_endpoint: String,
    /// Checked only when used.
    pub(super) registration_endpoint: Option<String>,
}

/// The `Bearer` challenge parameters the flow uses.
#[derive(Debug, Default, PartialEq, Eq)]
struct Challenge {
    metadata: Option<String>,
    scope: Option<String>,
}

/// One parsed challenge: its scheme and its `(name, value)` parameters.
type Parsed = (String, Vec<(String, String)>);

/// What protected resource metadata says.
#[derive(Debug, PartialEq, Eq)]
struct Described {
    resource: String,
    authorization_server: String,
    scopes: Option<String>,
}

/// Discovers the authorization server of the MCP endpoint `target`.
pub(super) async fn discover(target: &Url, listed: &Listed) -> Result<Found, Fault> {
    let challenge = probe(target, listed).await?;
    let document = match &challenge.metadata {
        Some(url) => document(&remote(url, listed)?, listed).await?,
        None => first(&protected_resource_urls(target), listed).await?,
    }
    .ok_or(Fault::Unavailable)?;
    let described = protected_resource(&document, target)?;
    let issuer = remote(&described.authorization_server, listed)?;
    let document = first(&authorization_server_urls(&issuer), listed)
        .await?
        .ok_or(Fault::Unavailable)?;
    Ok(Found {
        resource: described.resource,
        scope: challenge.scope.or(described.scopes),
        server: authorization_server(&document, &issuer, listed)?,
    })
}

/// The `Bearer` challenge of an unauthenticated `GET` of `target`; empty
/// when the server does not answer `401` with one.
async fn probe(target: &Url, listed: &Listed) -> Result<Challenge, Fault> {
    let Ok(response) = client(target, listed)
        .await?
        .get(target.clone())
        .header(ACCEPT, "text/event-stream")
        .timeout(PROBE_TIMEOUT)
        .send()
        .await
    else {
        return Ok(Challenge::default());
    };
    if response.status() != StatusCode::UNAUTHORIZED {
        return Ok(Challenge::default());
    }
    bearer(
        response
            .headers()
            .get_all(WWW_AUTHENTICATE)
            .iter()
            .filter_map(|value| value.to_str().ok()),
    )
}

/// The first `Bearer` challenge among `values`. A value that does not
/// parse is skipped; a `Bearer` challenge repeating a parameter, or with
/// a malformed scope, is `Unavailable`.
fn bearer<'a>(values: impl IntoIterator<Item = &'a str>) -> Result<Challenge, Fault> {
    let found = values
        .into_iter()
        .filter(|value| value.len() <= MAX_CHALLENGE_BYTES)
        .filter_map(challenges)
        .flatten()
        .find(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"));
    let Some((_, params)) = found else {
        return Ok(Challenge::default());
    };
    let mut challenge = Challenge::default();
    for (name, value) in params {
        let slot = match name.as_str() {
            "resource_metadata" => &mut challenge.metadata,
            "scope" => &mut challenge.scope,
            _ => continue,
        };
        if slot.replace(value).is_some() {
            return Err(Fault::Unavailable);
        }
    }
    if let Some(scope) = challenge.scope.take() {
        challenge.scope =
            normalized_scope(scope.split_ascii_whitespace()).map_err(|_| Fault::Unavailable)?;
    }
    Ok(challenge)
}

/// The challenges of one `WWW-Authenticate` value (RFC 9110 §11.6.1),
/// each a scheme with its parameters (names lowercased, quoted values
/// unescaped). A token68 is skipped. `None` when malformed.
fn challenges(value: &str) -> Option<Vec<Parsed>> {
    let bytes = value.as_bytes();
    let mut at = 0;
    let mut found: Vec<Parsed> = Vec::new();
    loop {
        skip(bytes, &mut at, |byte| matches!(byte, b' ' | b'\t' | b','));
        if at == bytes.len() {
            return Some(found);
        }
        let name = word(bytes, &mut at)?;
        skip(bytes, &mut at, |byte| matches!(byte, b' ' | b'\t'));
        if bytes.get(at) != Some(&b'=') {
            found.push((name, Vec::new()));
            continue;
        }
        at += 1;
        skip(bytes, &mut at, |byte| matches!(byte, b' ' | b'\t'));
        let (_, params) = found.last_mut()?;
        match bytes.get(at) {
            Some(b'"') => params.push((name.to_ascii_lowercase(), quoted(bytes, &mut at)?)),
            Some(&byte) if word_byte(byte) => {
                params.push((name.to_ascii_lowercase(), word(bytes, &mut at)?));
            }
            // A token68 (`abc==`): its padding, then the end of it.
            _ => skip(bytes, &mut at, |byte| byte == b'='),
        }
        skip(bytes, &mut at, |byte| matches!(byte, b' ' | b'\t'));
        if at < bytes.len() && bytes[at] != b',' {
            return None;
        }
    }
}

fn skip(bytes: &[u8], at: &mut usize, mut what: impl FnMut(u8) -> bool) {
    while bytes.get(*at).is_some_and(|byte| what(*byte)) {
        *at += 1;
    }
}

/// An RFC 9110 token or token68 body at `at`, non-empty.
fn word(bytes: &[u8], at: &mut usize) -> Option<String> {
    let start = *at;
    skip(bytes, at, word_byte);
    (*at > start).then(|| String::from_utf8_lossy(&bytes[start..*at]).into_owned())
}

fn word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~/".contains(&byte)
}

/// The quoted string starting at `at`, unescaped; `None` when it does not
/// end or holds a control character.
fn quoted(bytes: &[u8], at: &mut usize) -> Option<String> {
    let mut text = Vec::new();
    *at += 1;
    loop {
        let byte = *bytes.get(*at)?;
        *at += 1;
        match byte {
            b'"' => return String::from_utf8(text).ok(),
            b'\\' => {
                let escaped = *bytes.get(*at)?;
                *at += 1;
                text.push(escaped);
            }
            _ => text.push(byte),
        }
        if text
            .last()
            .is_some_and(|byte| byte.is_ascii_control() && *byte != b'\t')
        {
            return None;
        }
    }
}

/// The protected resource metadata URLs of `target`: at its path (when
/// it has one), then at the root.
fn protected_resource_urls(target: &Url) -> Vec<String> {
    let origin = target.origin().ascii_serialization();
    let path = target.path().trim_end_matches('/');
    let mut urls = Vec::with_capacity(2);
    if !path.is_empty() {
        urls.push(format!("{origin}{PROTECTED_RESOURCE}{path}"));
    }
    urls.push(format!("{origin}{PROTECTED_RESOURCE}"));
    urls
}

/// The authorization server metadata URLs of `issuer`, in the order the
/// MCP specification gives.
fn authorization_server_urls(issuer: &Url) -> Vec<String> {
    let origin = issuer.origin().ascii_serialization();
    let path = issuer.path().trim_end_matches('/');
    if path.is_empty() {
        vec![
            format!("{origin}{AUTHORIZATION_SERVER}"),
            format!("{origin}{OPENID}"),
        ]
    } else {
        vec![
            format!("{origin}{AUTHORIZATION_SERVER}{path}"),
            format!("{origin}{OPENID}{path}"),
            format!("{origin}{path}{OPENID}"),
        ]
    }
}

/// The first JSON document found among `urls`.
async fn first(urls: &[String], listed: &Listed) -> Result<Option<Zeroizing<Vec<u8>>>, Fault> {
    for url in urls {
        if let Some(body) = document(&remote(url, listed)?, listed).await? {
            return Ok(Some(body));
        }
    }
    Ok(None)
}

/// The JSON document at `url`; `None` when the server answers 4xx other
/// than 429.
async fn document(url: &Url, listed: &Listed) -> Result<Option<Zeroizing<Vec<u8>>>, Fault> {
    let response = client(url, listed)
        .await?
        .get(url.clone())
        .header(ACCEPT, JSON)
        .timeout(REQUEST_TIMEOUT)
        .send()
        .await
        .map_err(|_| Fault::Unavailable)?;
    match response.status() {
        StatusCode::OK => json_body(response).await.map(Some),
        StatusCode::TOO_MANY_REQUESTS => Err(Fault::Limited),
        status if status.is_client_error() => Ok(None),
        _ => Err(Fault::Unavailable),
    }
}

/// Validates protected resource metadata (RFC 9728) for `target`.
fn protected_resource(body: &[u8], target: &Url) -> Result<Described, Fault> {
    #[derive(Deserialize)]
    struct Metadata {
        resource: String,
        #[serde(default)]
        authorization_servers: Vec<String>,
        scopes_supported: Option<Vec<String>>,
        bearer_methods_supported: Option<Vec<String>>,
    }

    let metadata: Metadata = serde_json::from_slice(body).map_err(|_| Fault::Unavailable)?;
    let covered = metadata.resource.len() <= MAX_RESOURCE_BYTES
        && metadata
            .resource
            .bytes()
            .all(|byte| (0x21..=0x7e).contains(&byte))
        && Url::parse(&metadata.resource).is_ok_and(|declared| covers(&declared, target));
    let header = metadata
        .bearer_methods_supported
        .is_none_or(|methods| methods.iter().any(|method| method == "header"));
    let Some(authorization_server) = metadata.authorization_servers.into_iter().next() else {
        return Err(Fault::Unavailable);
    };
    if !covered || !header {
        return Err(Fault::Unavailable);
    }
    let scopes = match &metadata.scopes_supported {
        Some(scopes) => {
            normalized_scope(scopes.iter().map(String::as_str)).map_err(|_| Fault::Unavailable)?
        }
        None => None,
    };
    Ok(Described {
        resource: metadata.resource,
        authorization_server,
        scopes,
    })
}

/// Whether the resource identifier `declared` names `target`: the same
/// scheme, host, and port, and a path equal to `target`'s or a
/// path-segment prefix of it (trailing slashes aside); no user info,
/// query, or fragment.
fn covers(declared: &Url, target: &Url) -> bool {
    if declared.scheme() != target.scheme()
        || declared.host() != target.host()
        || declared.port_or_known_default() != target.port_or_known_default()
        || !declared.username().is_empty()
        || declared.password().is_some()
        || declared.query().is_some()
        || declared.fragment().is_some()
    {
        return false;
    }
    let base = declared.path().trim_end_matches('/');
    let path = target.path().trim_end_matches('/');
    path.strip_prefix(base)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Validates authorization server metadata (RFC 8414, or OpenID Connect
/// discovery) fetched for `issuer`.
fn authorization_server(body: &[u8], issuer: &Url, listed: &Listed) -> Result<Server, Fault> {
    #[derive(Deserialize)]
    struct Metadata {
        issuer: String,
        authorization_endpoint: String,
        token_endpoint: String,
        registration_endpoint: Option<String>,
        response_types_supported: Option<Vec<String>>,
        grant_types_supported: Option<Vec<String>>,
        code_challenge_methods_supported: Option<Vec<String>>,
        token_endpoint_auth_methods_supported: Option<Vec<String>>,
        authorization_response_iss_parameter_supported: Option<bool>,
    }

    /// Whether `list` names `value`; `absent` when there is no list.
    fn offers(list: Option<&Vec<String>>, value: &str, absent: bool) -> bool {
        list.map_or(absent, |list| list.iter().any(|item| item == value))
    }

    let metadata: Metadata = serde_json::from_slice(body).map_err(|_| Fault::Unavailable)?;
    let same_issuer = Url::parse(&metadata.issuer).is_ok_and(|stated| stated == *issuer);
    // `response_types_supported` is required (RFC 8414) and must offer
    // `code`. An absent `grant_types_supported` means the code grant is
    // offered. An absent auth method list is not taken as refusing public
    // clients, which many servers leave unstated; a list must offer
    // `none`. PKCE has no default: without `S256` the flow does not start.
    let usable = offers(
        metadata.code_challenge_methods_supported.as_ref(),
        "S256",
        false,
    ) && offers(metadata.response_types_supported.as_ref(), "code", false)
        && offers(
            metadata.grant_types_supported.as_ref(),
            "authorization_code",
            true,
        )
        && offers(
            metadata.token_endpoint_auth_methods_supported.as_ref(),
            "none",
            true,
        );
    if !same_issuer || !usable {
        return Err(Fault::Unavailable);
    }
    let authorization_endpoint = remote(&metadata.authorization_endpoint, listed)?;
    remote(&metadata.token_endpoint, listed)?;
    Ok(Server {
        issuer: metadata.issuer,
        iss_required: metadata.authorization_response_iss_parameter_supported == Some(true),
        authorization_endpoint,
        token_endpoint: metadata.token_endpoint,
        registration_endpoint: metadata.registration_endpoint,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap_or_else(|_| panic!("bad test URL {text}"))
    }

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn challenges_parse_params_quotes_and_token68() {
        let parsed = challenges(
            r#"Basic realm="a, b", Bearer resource_metadata="https://mcp.example.com/.well-known/oauth-protected-resource", Scope = "files:read  x\"y", error=invalid_token, Negotiate abc/+==, Next"#,
        );
        let expected = vec![
            ("Basic".to_owned(), pairs(&[("realm", "a, b")])),
            (
                "Bearer".to_owned(),
                pairs(&[
                    (
                        "resource_metadata",
                        "https://mcp.example.com/.well-known/oauth-protected-resource",
                    ),
                    ("scope", "files:read  x\"y"),
                    ("error", "invalid_token"),
                ]),
            ),
            ("Negotiate".to_owned(), Vec::new()),
            ("Next".to_owned(), Vec::new()),
        ];
        assert_eq!(parsed, Some(expected));
        for malformed in [
            r#"Bearer scope="open"#,
            "=x",
            "Bearer realm=a b=c",
            "Bearer realm=\"a\u{1}\"",
            "Bearer realm=a;b",
        ] {
            assert_eq!(challenges(malformed), None, "{malformed}");
        }
    }

    #[test]
    fn the_first_bearer_challenge_counts() {
        let challenge = bearer([
            "Basic realm=x",
            "Negotiate, bearer scope=\"a  b\", resource_metadata=\"https://mcp.example.com/m\"",
            "Bearer scope=other",
        ]);
        assert_eq!(
            challenge,
            Ok(Challenge {
                metadata: Some("https://mcp.example.com/m".to_owned()),
                scope: Some("a b".to_owned()),
            })
        );
        assert_eq!(
            bearer(["Basic realm=x", "garbage \"", "Bearer"]),
            Ok(Challenge::default())
        );
        assert_eq!(bearer(["Bearer scope=a, scope=b"]), Err(Fault::Unavailable));
        let key = format!("{}{}", "AKIA", "ABCDEFGH23456789");
        let leaky = format!("Bearer scope=\"read {key}\"");
        assert_eq!(bearer([leaky.as_str()]), Err(Fault::Unavailable));
        assert_eq!(bearer(["Bearer scope=\"a\\\\b\""]), Err(Fault::Unavailable));
        let long = format!("Bearer scope={}", "a".repeat(MAX_CHALLENGE_BYTES));
        assert_eq!(bearer([long.as_str()]), Ok(Challenge::default()));
    }

    #[test]
    fn well_known_urls_follow_the_specified_order() {
        assert_eq!(
            protected_resource_urls(&url("https://MCP.example.com/public/mcp/")),
            [
                "https://mcp.example.com/.well-known/oauth-protected-resource/public/mcp",
                "https://mcp.example.com/.well-known/oauth-protected-resource",
            ]
        );
        assert_eq!(
            protected_resource_urls(&url("http://127.0.0.1:8080")),
            ["http://127.0.0.1:8080/.well-known/oauth-protected-resource"]
        );
        assert_eq!(
            authorization_server_urls(&url("https://auth.example.com:8443/tenant1/")),
            [
                "https://auth.example.com:8443/.well-known/oauth-authorization-server/tenant1",
                "https://auth.example.com:8443/.well-known/openid-configuration/tenant1",
                "https://auth.example.com:8443/tenant1/.well-known/openid-configuration",
            ]
        );
        assert_eq!(
            authorization_server_urls(&url("https://auth.example.com")),
            [
                "https://auth.example.com/.well-known/oauth-authorization-server",
                "https://auth.example.com/.well-known/openid-configuration",
            ]
        );
    }

    #[test]
    fn a_resource_covers_only_its_own_endpoint() {
        let target = url("https://mcp.example.com/a/mcp");
        for declared in [
            "https://mcp.example.com/a/mcp",
            "https://mcp.example.com/a/mcp/",
            "https://MCP.example.com:443/a",
            "https://mcp.example.com",
            "https://mcp.example.com/",
        ] {
            assert!(covers(&url(declared), &target), "{declared}");
        }
        for declared in [
            "https://mcp.example.com/a/mcpx",
            "https://mcp.example.com/a/m",
            "https://mcp.example.com/b",
            "https://mcp.example.com/a/mcp/more",
            "http://mcp.example.com/a/mcp",
            "https://mcp.example.com:8443/a/mcp",
            "https://evil.example.com/a/mcp",
            "https://mcp.example.com.evil.example/a/mcp",
            "https://u@mcp.example.com/a/mcp",
            "https://mcp.example.com/a/mcp?x",
            "https://mcp.example.com/a/mcp#x",
        ] {
            assert!(!covers(&url(declared), &target), "{declared}");
        }
    }

    #[test]
    fn protected_resource_metadata_is_bound_to_the_endpoint() {
        let target = url("https://mcp.example.com/mcp");
        let ok = protected_resource(
            br#"{"resource":"https://mcp.example.com/mcp","authorization_servers":["https://auth.example.com","https://other.example.com"],"scopes_supported":["read","write"],"bearer_methods_supported":["header"]}"#,
            &target,
        );
        assert_eq!(
            ok,
            Ok(Described {
                resource: "https://mcp.example.com/mcp".to_owned(),
                authorization_server: "https://auth.example.com".to_owned(),
                scopes: Some("read write".to_owned()),
            })
        );
        let bare = protected_resource(
            br#"{"resource":"https://mcp.example.com","authorization_servers":["https://auth.example.com"],"scopes_supported":[]}"#,
            &target,
        );
        assert_eq!(bare.map(|described| described.scopes), Ok(None));
        for body in [
            r#"{"resource":"https://evil.example.com/mcp","authorization_servers":["https://auth.example.com"]}"#,
            r#"{"resource":"https://mcp.example.com/other","authorization_servers":["https://auth.example.com"]}"#,
            r#"{"resource":"https://mcp.example.com/mcp","authorization_servers":[]}"#,
            r#"{"resource":"https://mcp.example.com/mcp"}"#,
            r#"{"authorization_servers":["https://auth.example.com"]}"#,
            r#"{"resource":"https://mcp.example.com/mcp","authorization_servers":["https://auth.example.com"],"bearer_methods_supported":["body"]}"#,
            r#"{"resource":"https://mcp.example.com/mcp","authorization_servers":["https://auth.example.com"],"scopes_supported":["a b"]}"#,
            r#"{"resource":"https://mcp.example.com/mcp ","authorization_servers":["https://auth.example.com"]}"#,
            "not json",
        ] {
            assert_eq!(
                protected_resource(body.as_bytes(), &target),
                Err(Fault::Unavailable),
                "{body}"
            );
        }
    }

    fn metadata(changes: &[(&str, serde_json::Value)]) -> Vec<u8> {
        let mut metadata = serde_json::json!({
            "issuer": "https://auth.example.com",
            "authorization_endpoint": "https://auth.example.com/authorize",
            "token_endpoint": "https://auth.example.com/token",
            "registration_endpoint": "https://auth.example.com/register",
            "response_types_supported": ["code"],
            "code_challenge_methods_supported": ["plain", "S256"],
        });
        for (name, value) in changes {
            if value.is_null() {
                if let Some(fields) = metadata.as_object_mut() {
                    fields.remove(*name);
                }
            } else {
                metadata[*name] = value.clone();
            }
        }
        serde_json::to_vec(&metadata).unwrap_or_default()
    }

    #[test]
    fn authorization_server_metadata_must_match_its_issuer_and_offer_s256() {
        let issuer = url("https://auth.example.com");
        let listed = Listed::default();
        let server = authorization_server(&metadata(&[]), &issuer, &listed);
        let server = server.map(|server| {
            (
                server.issuer,
                server.iss_required,
                server.authorization_endpoint.to_string(),
                server.token_endpoint,
                server.registration_endpoint,
            )
        });
        assert_eq!(
            server,
            Ok((
                "https://auth.example.com".to_owned(),
                false,
                "https://auth.example.com/authorize".to_owned(),
                "https://auth.example.com/token".to_owned(),
                Some("https://auth.example.com/register".to_owned()),
            ))
        );
        let promised = authorization_server(
            &metadata(&[
                (
                    "authorization_response_iss_parameter_supported",
                    true.into(),
                ),
                (
                    "grant_types_supported",
                    serde_json::json!(["authorization_code", "refresh_token"]),
                ),
                (
                    "token_endpoint_auth_methods_supported",
                    serde_json::json!(["none"]),
                ),
            ]),
            &issuer,
            &listed,
        );
        assert_eq!(promised.map(|server| server.iss_required), Ok(true));
        let refused: [&[(&str, serde_json::Value)]; 8] = [
            &[("issuer", "https://evil.example.com".into())],
            &[("issuer", "https://auth.example.com/tenant".into())],
            &[("code_challenge_methods_supported", serde_json::Value::Null)],
            &[(
                "code_challenge_methods_supported",
                serde_json::json!(["plain"]),
            )],
            &[("response_types_supported", serde_json::json!(["token"]))],
            &[(
                "grant_types_supported",
                serde_json::json!(["client_credentials"]),
            )],
            &[(
                "token_endpoint_auth_methods_supported",
                serde_json::json!(["client_secret_basic"]),
            )],
            &[("token_endpoint", serde_json::Value::Null)],
        ];
        for changes in refused {
            assert_eq!(
                authorization_server(&metadata(changes), &issuer, &listed).map(|_| ()),
                Err(Fault::Unavailable)
            );
        }
        let plain = authorization_server(
            &metadata(&[("token_endpoint", "http://auth.example.com/token".into())]),
            &issuer,
            &listed,
        );
        assert_eq!(plain.map(|_| ()), Err(Fault::Forbidden));
        let fragment = authorization_server(
            &metadata(&[(
                "authorization_endpoint",
                "https://auth.example.com/authorize#x".into(),
            )]),
            &issuer,
            &listed,
        );
        assert_eq!(fragment.map(|_| ()), Err(Fault::Forbidden));
    }
}
