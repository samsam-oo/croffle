//! What every HTTP entry point and domain operation answers and accepts: the
//! JSON bodies of a [`Fault`], the security headers, whether a request comes
//! from the engine's own origin, and the limits of a request.

use std::time::Duration;

use axum::http::header::{self, HeaderMap, HeaderName, HeaderValue};
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use croffle_proto::MAX_CHAT_TEXT_BYTES;

use crate::Fault;
use crate::ingress::ClientAddr;

/// Longest accepted request target (path plus query), in bytes.
pub const MAX_URI_LEN: usize = 2048;
/// Default domain input limit and pairing HTTP body limit, in bytes.
pub const MAX_JSON_BYTES: usize = 1024;
/// Largest Documents domain input, in bytes.
pub const MAX_DOCUMENT_BYTES: usize = 128 * 1024;
/// BotProfile: even fully escaped, a 64 KiB SOUL and a
/// base64-encoded 32 KiB photo fit alongside the name, bio and envelope.
pub const MAX_BOT_PROFILE_BYTES: usize = 648 * 1024;
/// Largest BotImport domain input with chats or notes, in bytes.
pub const MAX_BOT_IMPORT_BYTES: usize = 32 * 1024 * 1024;
/// Imports of only personality, memory and skills retain their smaller bound.
pub(crate) const MAX_BOT_PROFILE_IMPORT_BYTES: usize = 1024 * 1024;
/// The selected folder and optional file path of a node preview.
pub(crate) const MAX_NODE_IMPORT_BYTES: usize = 8 * 1024;
/// Largest AiSettingsSet domain input, in bytes:
/// a bot's largest AI order ([`MAX_STEPS`](crate::settings::MAX_STEPS)
/// steps of the longest provider, account IDs, models, and efforts, all in
/// Fast mode) fits.
pub const MAX_AI_SETTINGS_BYTES: usize = 128 * 1024;
/// Largest AiDreamsChange or Skills domain input, including an
/// escaped skill draft.
pub const MAX_IDEA_BYTES: usize = 64 * 1024;
/// Largest SchedulesChange domain input, in bytes: a schedule's text of 2048
/// bytes, however it is escaped, and 1 KiB for the rest.
pub const MAX_SCHEDULE_BYTES: usize = 6 * 2048 + 1024;
/// Largest ChatTreeChange domain input, in bytes:
/// a group chat of the most members with the longest IDs and title fits.
pub const MAX_TREE_BYTES: usize = 4 * 1024;
/// Largest NodeSetScopes domain input, including two lists of up to
/// 128 bot IDs each (the proposed grant and the one the device reviewed).
pub const MAX_NODE_GRANT_BYTES: usize = 8 * 1024;
/// Largest accepted notification registration body in bytes, for either
/// a gateway send token or a Web Push subscription.
pub const MAX_NOTIFICATIONS_BYTES: usize = 8 * 1024;
/// Largest McpChange domain input, in bytes: an
/// added server with the longest name and URL, even fully escaped, and the
/// most bots of the longest IDs fits.
pub const MAX_MCP_BYTES: usize = 16 * 1024;
/// Largest MCP OAuth domain input, in bytes: a start with a long client ID and
/// scope fits, and so does a query as long as the redirect target takes
/// ([`MAX_URI_LEN`]).
pub const MAX_MCP_OAUTH_BYTES: usize = 4 * 1024;
/// Largest IntegrationsChange domain input, in
/// bytes: the longest label, even fully escaped, with the most bots of the
/// longest IDs fits.
pub const MAX_INTEGRATIONS_BYTES: usize = 8 * 1024;
/// Largest ChannelsChange domain input, in bytes:
/// the largest stored configuration fits twice.
pub const MAX_CHANNELS_BYTES: usize = 128 * 1024;
/// A shared room request, including an owner's fully escaped reply and rule.
pub const MAX_PEOPLE_BYTES: usize = 64 * 1024;
/// A profile update with an encoded avatar.
pub const MAX_ACCOUNTS_BYTES: usize = 128 * 1024;
/// A sharing update with escaped rules for every one of 64 bots.
pub const MAX_SOCIAL_BYTES: usize = 544 * 1024;
/// Largest Manage domain input, in bytes: two
/// of the longest secrets a channel takes, even fully escaped, fit.
pub const MAX_MANAGE_BYTES: usize = 64 * 1024;
/// Largest external MCP body and ConnectedApps domain input, in bytes:
/// the longest chat text, even fully escaped, fits.
pub const MAX_CONNECT_BYTES: usize = 128 * 1024;
const _: () = assert!(MAX_CONNECT_BYTES > 6 * MAX_CHAT_TEXT_BYTES + 1024);
/// Largest accepted request body of `POST /oauth/register` and `POST
/// /oauth/token`, in bytes.
pub const MAX_OAUTH_BYTES: usize = 8 * 1024;
/// Longest accepted request target of `GET /oauth/authorize`, in bytes: an
/// app's opaque `state` can be long.
pub const MAX_AUTHORIZE_URI_LEN: usize = 8 * 1024;
/// Upper bound for handling one request.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// Accepting a member invitation can create and migrate a PostgreSQL database.
pub const ACCOUNTS_TIMEOUT: Duration = Duration::from_secs(60);
/// Receive the reviewed history, check pictures and commit the import.
pub(crate) const BOT_IMPORT_TIMEOUT: Duration = Duration::from_secs(120);
/// A node preview can transfer a database in chunks over the node link.
pub(crate) const NODE_IMPORT_TIMEOUT: Duration = Duration::from_secs(180);
/// Upper bound for MCP OAuth operations and the redirect target, which
/// contact an MCP server's authorization server.
pub const MCP_OAUTH_TIMEOUT: Duration = Duration::from_secs(60);
/// Upper bound for IntegrationsChange, which contacts an integration
/// provider.
pub const INTEGRATIONS_TIMEOUT: Duration = Duration::from_secs(60);
/// Upper bound for ChannelsChange, which checks new secrets with the
/// chat platform.
pub const CHANNELS_TIMEOUT: Duration = Duration::from_secs(60);
/// Upper bound for VaultRequestsChange: finding a login takes up to
/// two password manager lookups of 15 seconds, one after the other, besides
/// its own work.
pub const SECRET_REQUESTS_TIMEOUT: Duration =
    Duration::from_secs(30).saturating_add(REQUEST_TIMEOUT);
/// Upper bound for ImageUpload: the largest picture arrives in
/// time at 1 Mbit/s.
pub const IMAGE_TIMEOUT: Duration = Duration::from_secs(60);
/// Upper bound for a credited file upload: the largest body arrives in time
/// at 1 Mbit/s.
pub const FILE_TIMEOUT: Duration = Duration::from_secs(180);

const SECURITY_HEADERS: [(HeaderName, &str); 4] = [
    (header::CACHE_CONTROL, "no-store"),
    (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    (
        header::CONTENT_SECURITY_POLICY,
        "default-src 'none'; frame-ancestors 'none'",
    ),
    (header::REFERRER_POLICY, "no-referrer"),
];

/// Only the admitted client address can qualify for plain HTTP, never
/// the Host. Require a valid Host even when the client omits Origin.
pub(crate) fn vault_transport(headers: &HeaderMap, client: &ClientAddr) -> bool {
    (client.https() || client.is_local()) && requested(headers, client).is_some()
}

/// Whether the request carries no `Origin` (a non-browser client) or
/// exactly one that names the origin the request was sent to: the scheme
/// the client used (HTTPS only when the trusted proxy says so) and the
/// `Host` authority, with default ports normalized. `Origin: null`, opaque,
/// malformed, or duplicated values are refused.
pub(crate) fn same_origin(headers: &HeaderMap, client: &ClientAddr) -> bool {
    let mut origins = headers.get_all(header::ORIGIN).iter();
    let Some(origin) = origins.next() else {
        return true;
    };
    if origins.next().is_some() {
        return false;
    }
    let Ok(origin) = origin.to_str() else {
        return false;
    };
    let (Ok(claimed), Some(own)) = (url::Url::parse(origin), requested(headers, client)) else {
        return false;
    };
    // Browsers send the canonical serialization; anything else (a path,
    // credentials, upper case, an explicit default port) is not an origin.
    let claimed = claimed.origin();
    claimed.is_tuple() && claimed.ascii_serialization() == origin && claimed == own.origin()
}

/// The URL of the origin a request was sent to, with the path `/`: the
/// scheme the client used and the single `Host` authority, normalized.
/// `None` for a missing, repeated, or malformed `Host`.
fn requested(headers: &HeaderMap, client: &ClientAddr) -> Option<url::Url> {
    let mut hosts = headers.get_all(header::HOST).iter();
    let (Some(host), None) = (hosts.next(), hosts.next()) else {
        return None;
    };
    let host = host.to_str().ok()?;
    if host.is_empty() || host.contains(['/', '\\', '@', '?', '#']) {
        return None;
    }
    let scheme = if client.https() { "https" } else { "http" };
    url::Url::parse(&format!("{scheme}://{host}")).ok()
}

/// [`requested`] when OAuth or a room invitation may use it: HTTPS, or plain HTTP to
/// `localhost` or a loopback address.
pub(crate) fn own_origin(headers: &HeaderMap, client: &ClientAddr) -> Option<url::Url> {
    let url = requested(headers, client)?;
    (client.https() || loopback_origin(&url)).then_some(url)
}

pub(crate) fn loopback_origin(url: &url::Url) -> bool {
    match url.host() {
        Some(url::Host::Domain(name)) => name == "localhost",
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

/// Responds with the JSON body `{"error":"<code>"}` and the status that
/// matches `fault`.
pub(crate) fn fault(fault: Fault) -> Response {
    match fault {
        Fault::Invalid => json(StatusCode::BAD_REQUEST, r#"{"error":"invalid"}"#),
        Fault::Unauthorized => json(StatusCode::UNAUTHORIZED, r#"{"error":"unauthorized"}"#),
        Fault::Forbidden => json(StatusCode::FORBIDDEN, r#"{"error":"forbidden"}"#),
        Fault::Limited => json(StatusCode::TOO_MANY_REQUESTS, r#"{"error":"limited"}"#),
        Fault::Runaway => json(StatusCode::TOO_MANY_REQUESTS, r#"{"error":"runaway"}"#),
        Fault::Conflict => json(StatusCode::CONFLICT, r#"{"error":"conflict"}"#),
        Fault::Unavailable => json(
            StatusCode::SERVICE_UNAVAILABLE,
            r#"{"error":"unavailable"}"#,
        ),
    }
}

/// The answer to a request that took too long.
pub(crate) fn timed_out() -> Response {
    json(StatusCode::SERVICE_UNAVAILABLE, r#"{"error":"timeout"}"#)
}

/// Responds with a fixed JSON document.
pub(crate) fn json(status: StatusCode, body: impl Into<axum::body::Body>) -> Response {
    (
        status,
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        )],
        body.into(),
    )
        .into_response()
}

/// Adds every security header the handler did not set itself; only the web
/// UI sets its own `Cache-Control` and content security policy.
pub(crate) fn add_security_headers(response: &mut Response) {
    let headers = response.headers_mut();
    for (name, value) in SECURITY_HEADERS {
        if !headers.contains_key(&name) {
            headers.insert(name, HeaderValue::from_static(value));
        }
    }
}

/// Response for a request the ingress policy denies: the same for every
/// reason, with the security headers of every other response.
pub(crate) fn forbidden() -> Response {
    let mut response = json(StatusCode::FORBIDDEN, r#"{"error":"forbidden"}"#);
    add_security_headers(&mut response);
    response
}

/// Standard methods are logged by name; extension methods are client
/// controlled and logged only as `OTHER`.
pub(crate) fn method_label(method: &Method) -> &'static str {
    match *method {
        Method::GET => "GET",
        Method::HEAD => "HEAD",
        Method::POST => "POST",
        Method::PUT => "PUT",
        Method::DELETE => "DELETE",
        Method::PATCH => "PATCH",
        Method::OPTIONS => "OPTIONS",
        Method::TRACE => "TRACE",
        Method::CONNECT => "CONNECT",
        _ => "OTHER",
    }
}

#[cfg(test)]
mod tests {
    use axum::http::Uri;

    use super::*;

    #[test]
    fn handlers_may_set_their_own_cache_and_policy() {
        let mut own = Response::new(axum::body::Body::empty());
        own.headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("max-age=1"));
        add_security_headers(&mut own);
        assert_eq!(own.headers()[header::CACHE_CONTROL], "max-age=1");
        assert_eq!(own.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        let mut plain = Response::new(axum::body::Body::empty());
        add_security_headers(&mut plain);
        for (name, value) in SECURITY_HEADERS {
            assert_eq!(plain.headers()[&name], value);
        }
    }

    #[test]
    fn extension_methods_are_not_logged_verbatim() {
        let custom = Method::from_bytes(b"EXFILTRATE").expect("valid extension method token");
        assert_eq!(method_label(&custom), "OTHER");
        assert_eq!(method_label(&Method::PATCH), "PATCH");
    }

    fn client(https: bool) -> ClientAddr {
        forwarded_client("127.0.0.1", https)
    }

    fn forwarded_client(ip: &str, https: bool) -> ClientAddr {
        let key = "ab".repeat(32);
        let policy = crate::ingress::IngressPolicy::from_lookup(|name| match name {
            crate::ingress::PROXY_KEY => Some(key.clone().into()),
            crate::ingress::ALLOW_PUBLIC => Some("1".into()),
            _ => None,
        })
        .expect("valid proxy key");
        let mut headers = HeaderMap::new();
        for (name, value) in [
            (crate::ingress::PROXY_KEY_HEADER, key.as_str()),
            (crate::ingress::FORWARDED_FOR_HEADER, ip),
            (
                HeaderName::from_static("x-forwarded-proto"),
                if https { "https" } else { "http" },
            ),
        ] {
            headers.insert(name, HeaderValue::from_str(value).expect("valid value"));
        }
        let peer = std::net::IpAddr::from([127, 0, 0, 1]);
        policy
            .admit(peer, &Method::GET, &Uri::from_static("/"), &mut headers)
            .expect("admitted")
    }

    fn origin_allowed(host: Option<&str>, origins: &[&str], https: bool) -> bool {
        let mut headers = HeaderMap::new();
        if let Some(host) = host {
            headers.insert(header::HOST, HeaderValue::from_str(host).expect("valid"));
        }
        for origin in origins {
            headers.append(
                header::ORIGIN,
                HeaderValue::from_str(origin).expect("valid"),
            );
        }
        same_origin(&headers, &client(https))
    }

    #[test]
    fn origin_must_be_the_engines_own() {
        let host = Some("localhost:8080");
        assert!(origin_allowed(host, &[], false), "non-browser clients");
        assert!(origin_allowed(host, &["http://localhost:8080"], false));
        assert!(origin_allowed(
            Some("LOCALHOST:8080"),
            &["http://localhost:8080"],
            false
        ));
        assert!(origin_allowed(
            Some("engine.example.com"),
            &["https://engine.example.com"],
            true
        ));
        assert!(origin_allowed(
            Some("engine.example.com:443"),
            &["https://engine.example.com"],
            true
        ));
        for bad in [
            "null",
            "https://localhost:8080",
            "http://localhost:8081",
            "http://localhost",
            "http://evil.example.com",
            "http://localhost:8080/",
            "http://user@localhost:8080",
            "HTTP://localhost:8080",
            "file://localhost:8080",
            "",
        ] {
            assert!(!origin_allowed(host, &[bad], false), "{bad}");
        }
        assert!(!origin_allowed(
            host,
            &["http://localhost:8080", "http://localhost:8080"],
            false
        ));
        assert!(!origin_allowed(None, &["http://localhost:8080"], false));
        assert!(!origin_allowed(
            Some("localhost:8080@evil.example.com"),
            &["http://evil.example.com"],
            false
        ));
        // The scheme comes from the trusted proxy, not from the Origin.
        assert!(!origin_allowed(
            Some("engine.example.com"),
            &["https://engine.example.com"],
            false
        ));
    }

    #[test]
    fn vault_http_uses_the_admitted_client_not_the_host_or_proxy_peer() {
        let mut headers = HeaderMap::new();
        let lan = crate::ingress::IngressPolicy::default()
            .admit(
                [192, 168, 1, 2].into(),
                &Method::POST,
                &Uri::from_static("/api/vault"),
                &mut headers,
            )
            .expect("admitted client");
        headers.insert(header::HOST, HeaderValue::from_static("engine.example.com"));
        assert!(vault_transport(&headers, &lan));
        assert!(vault_transport(&headers, &client(false)));
        for ip in ["::ffff:192.168.1.2", "169.254.1.2", "fd00::2", "fe80::2"] {
            assert!(vault_transport(&headers, &forwarded_client(ip, false)));
        }
        let public = forwarded_client("203.0.113.2", false);
        let secure = forwarded_client("203.0.113.2", true);
        assert!(!vault_transport(&headers, &public));
        assert!(vault_transport(&headers, &secure));
        headers.insert(header::HOST, HeaderValue::from_static("localhost:8080"));
        assert!(!vault_transport(&headers, &public));
    }

    #[test]
    fn vault_requires_one_valid_host_even_without_origin() {
        for client in [client(false), client(true)] {
            let mut headers = HeaderMap::new();
            assert!(!vault_transport(&headers, &client));
            headers.insert(header::HOST, HeaderValue::from_static("bad/host"));
            assert!(!vault_transport(&headers, &client));
            headers.insert(header::HOST, HeaderValue::from_static("localhost"));
            headers.append(header::HOST, HeaderValue::from_static("localhost"));
            assert!(!vault_transport(&headers, &client));
        }
    }
}
