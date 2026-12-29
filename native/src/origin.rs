//! The single engine origin the shell trusts.
//!
//! The shell shows exactly one engine. Its origin (scheme, host, and port)
//! decides what the window may navigate to, which page may call the
//! key commands, and which keychain entry holds the device key.

use std::fmt;
use std::net::IpAddr;

use url::{Host, Origin, Url};

/// The engine origin used when none is configured: the Compose stack's
/// plain HTTP listener on loopback.
pub const DEFAULT_ORIGIN: &str = "http://127.0.0.1:8080";

/// Why a configured engine origin was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OriginError {
    /// Not an absolute URL.
    Malformed,
    /// Carries a user name or password.
    Credentials,
    /// Carries a path, query, or fragment.
    NotBare,
    /// A scheme other than `http` or `https`.
    Scheme,
    /// Plain `http` to a host that is not local.
    Insecure,
    /// A host name the shell does not accept.
    HostName,
    /// A host used by the app itself in WebView2.
    Reserved,
}

impl fmt::Display for OriginError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Malformed => "not an absolute URL",
            Self::Credentials => "must not contain a user name or password",
            Self::NotBare => "must be an origin without path, query, or fragment",
            Self::Scheme => "scheme must be http or https",
            Self::Insecure => {
                "plain http is allowed only for localhost and loopback, private, link-local, or unique-local addresses"
            }
            Self::HostName => "host name must be ASCII letters, digits, hyphens, and dots",
            Self::Reserved => "host name reserved for the app",
        })
    }
}

impl std::error::Error for OriginError {}

/// A validated engine origin.
#[derive(Debug, Clone)]
pub struct EngineOrigin {
    url: Url,
    origin: Origin,
    serialized: String,
    pattern: String,
}

impl EngineOrigin {
    /// Accepts `http(s)://host[:port]` (an optional trailing `/`) without
    /// credentials, path, query, or fragment. Plain `http` only for
    /// `localhost` and loopback, private IPv4, link-local, or IPv6
    /// unique-local addresses, the same rule the engine applies to pairing
    /// links. Domain names are limited to ASCII letters, digits, hyphens,
    /// and dots so that the origin is also a literal URL pattern.
    pub fn parse(input: &str) -> Result<Self, OriginError> {
        let url = Url::parse(input).map_err(|_| OriginError::Malformed)?;
        if !url.username().is_empty() || url.password().is_some() {
            return Err(OriginError::Credentials);
        }
        if url.path() != "/" || url.query().is_some() || url.fragment().is_some() {
            return Err(OriginError::NotBare);
        }
        let local = match url.host().ok_or(OriginError::Malformed)? {
            Host::Domain(name) => {
                if !domain(name) {
                    return Err(OriginError::HostName);
                }
                // WebView2 maps the app's custom protocols to HTTP hosts.
                // Never grant an engine capability to one of those hosts.
                if cfg!(windows) && reserved(name) {
                    return Err(OriginError::Reserved);
                }
                name == "localhost"
            }
            Host::Ipv4(ip) => local(IpAddr::V4(ip)),
            Host::Ipv6(ip) => local(IpAddr::V6(ip)),
        };
        match url.scheme() {
            "https" => {}
            "http" if local => {}
            "http" => return Err(OriginError::Insecure),
            _ => return Err(OriginError::Scheme),
        }
        let host = url.host_str().ok_or(OriginError::Malformed)?;
        let port = url.port_or_known_default().ok_or(OriginError::Malformed)?;
        let pattern = format!("{}://{host}:{port}", url.scheme());
        let origin = url.origin();
        let serialized = origin.ascii_serialization();
        Ok(Self {
            url,
            origin,
            serialized,
            pattern,
        })
    }

    /// The origin as a URL with path `/`, the page the window opens.
    pub fn url(&self) -> &Url {
        &self.url
    }

    /// `scheme://host[:port]`, without a default port or trailing slash.
    /// Used as the keychain account.
    pub fn as_str(&self) -> &str {
        &self.serialized
    }

    /// `scheme://host:port` with the port always written out: the remote
    /// URL pattern of the engine capability. A pattern without a port would
    /// match every port of the host.
    pub fn ipc_pattern(&self) -> &str {
        &self.pattern
    }

    /// Whether `url` is an `http(s)` URL with exactly this origin (scheme,
    /// host, and port, default ports normalized).
    pub fn allows(&self, url: &Url) -> bool {
        matches!(url.scheme(), "http" | "https") && url.origin() == self.origin
    }
}

/// Whether `host` is one that Tauri serves the app's custom protocols at.
pub(crate) fn reserved(host: &str) -> bool {
    matches!(
        host,
        "tauri.localhost" | "ipc.localhost" | "asset.localhost"
    )
}

/// An ASCII host name: dot-separated labels of 1 to 63 letters, digits,
/// or inner hyphens, at most 253 characters in total.
fn domain(name: &str) -> bool {
    name.len() <= 253
        && name.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                && !label.starts_with('-')
                && !label.ends_with('-')
        })
}

/// Loopback, private IPv4, link-local, or IPv6 unique-local.
fn local(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => v6.is_loopback() || v6.is_unique_local() || v6.is_unicast_link_local(),
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).expect("test URL")
    }

    #[test]
    fn default_origin_is_loopback_http() {
        let origin = EngineOrigin::parse(DEFAULT_ORIGIN).expect("default origin");
        assert_eq!(origin.as_str(), "http://127.0.0.1:8080");
        assert_eq!(origin.url().as_str(), "http://127.0.0.1:8080/");
    }

    #[test]
    fn accepts_bare_local_http_and_any_https_origin() {
        for (input, expected) in [
            ("http://localhost:8080/", "http://localhost:8080"),
            ("http://LOCALHOST:8080", "http://localhost:8080"),
            ("http://[::1]:8080", "http://[::1]:8080"),
            ("http://[fd00::5]:8080", "http://[fd00::5]:8080"),
            ("http://[fe80::1]:8080", "http://[fe80::1]:8080"),
            (
                "http://[::ffff:127.0.0.1]:8080",
                "http://[::ffff:7f00:1]:8080",
            ),
            ("https://engine.example.com", "https://engine.example.com"),
            (
                "https://engine.example.com:443/",
                "https://engine.example.com",
            ),
            (
                "https://engine.example.com:8443",
                "https://engine.example.com:8443",
            ),
            ("https://203.0.113.7:8443", "https://203.0.113.7:8443"),
        ] {
            let origin = EngineOrigin::parse(input).expect(input);
            assert_eq!(origin.as_str(), expected, "{input}");
        }
        // Private and link-local IPv4 hosts, built from octets.
        for (ip, port, expected_port) in [
            (Ipv4Addr::new(10, 1, 2, 3), ":8080", ":8080"),
            (Ipv4Addr::new(172, 16, 0, 9), "", ""),
            (Ipv4Addr::new(192, 168, 0, 10), ":80", ""),
            (Ipv4Addr::new(169, 254, 3, 4), ":8080", ":8080"),
        ] {
            let input = format!("http://{ip}{port}");
            let origin = EngineOrigin::parse(&input).expect("private origin");
            assert_eq!(
                origin.as_str(),
                format!("http://{ip}{expected_port}"),
                "{input}"
            );
        }
    }

    #[test]
    fn refuses_anything_but_a_bare_trusted_origin() {
        for (input, error) in [
            ("", OriginError::Malformed),
            ("127.0.0.1:8080", OriginError::Malformed),
            ("localhost:8080", OriginError::NotBare),
            ("//127.0.0.1:8080", OriginError::Malformed),
            ("http://user@127.0.0.1:8080", OriginError::Credentials),
            (
                "http://user:secret@127.0.0.1:8080",
                OriginError::Credentials,
            ),
            ("http://127.0.0.1:8080/app", OriginError::NotBare),
            ("http://127.0.0.1:8080/?", OriginError::NotBare),
            ("http://127.0.0.1:8080/#pair=x", OriginError::NotBare),
            ("http://127.0.0.1:8080?key=x", OriginError::NotBare),
            ("ws://127.0.0.1:8080", OriginError::Scheme),
            ("file:///", OriginError::Malformed),
            ("tauri://localhost/", OriginError::Scheme),
            ("http://203.0.113.7:8080", OriginError::Insecure),
            ("http://engine.example.com", OriginError::Insecure),
            ("http://localhost.example.com", OriginError::Insecure),
            ("http://0.0.0.0:8080", OriginError::Insecure),
            ("http://[::]:8080", OriginError::Insecure),
            ("http://[2001:db8::1]:8080", OriginError::Insecure),
            ("http://224.0.0.1", OriginError::Insecure),
            ("https://*.example.com", OriginError::HostName),
            ("https://engine_1.example.com", OriginError::HostName),
            ("https://-engine.example.com", OriginError::HostName),
            ("https://engine.example.com.", OriginError::HostName),
            ("https://engine..example.com", OriginError::HostName),
        ] {
            assert_eq!(EngineOrigin::parse(input).err(), Some(error), "{input:?}");
        }
    }

    #[test]
    fn webview2_hosts_cannot_be_selected_as_engines_on_windows() {
        for address in [
            "https://TAURI.localhost",
            "https://ipc.localhost:8443",
            "https://asset.localhost",
        ] {
            assert_eq!(
                EngineOrigin::parse(address).err(),
                cfg!(windows).then_some(OriginError::Reserved),
                "{address}"
            );
        }
        assert!(EngineOrigin::parse("http://tauri.localhost/").is_err());
        assert!(EngineOrigin::parse("https://tauri.localhost.example.com").is_ok());
    }

    #[test]
    fn allows_only_the_exact_origin() {
        let origin = EngineOrigin::parse("http://127.0.0.1:8080").expect("origin");
        for allowed in [
            "http://127.0.0.1:8080/",
            "http://127.0.0.1:8080/assets/app.js",
            "http://127.0.0.1:8080/?view=chat#top",
        ] {
            assert!(origin.allows(&url(allowed)), "{allowed}");
        }
        for refused in [
            "https://127.0.0.1:8080/",
            "http://127.0.0.1:8081/",
            "http://127.0.0.1/",
            "http://localhost:8080/",
            "http://127.0.0.2:8080/",
            "http://127.0.0.1.example.com:8080/",
            "ws://127.0.0.1:8080/ws",
            "blob:http://127.0.0.1:8080/0f6c3a3e-0000-4000-8000-000000000000",
            "data:text/html,hello",
            "about:blank",
            "file:///etc/hosts",
            "tauri://localhost/",
            "ipc://localhost/load_key",
            "javascript:alert(1)",
        ] {
            assert!(!origin.allows(&url(refused)), "{refused}");
        }
    }

    #[test]
    fn ipc_pattern_always_names_the_port() {
        for (input, expected) in [
            ("http://127.0.0.1:8080", "http://127.0.0.1:8080"),
            ("http://localhost", "http://localhost:80"),
            (
                "https://engine.example.com",
                "https://engine.example.com:443",
            ),
            (
                "https://engine.example.com:8443/",
                "https://engine.example.com:8443",
            ),
            ("http://[fd00::5]:8080", "http://[fd00::5]:8080"),
        ] {
            let origin = EngineOrigin::parse(input).expect(input);
            assert_eq!(origin.ipc_pattern(), expected, "{input}");
        }
    }

    #[test]
    fn default_ports_are_normalized() {
        let origin = EngineOrigin::parse("https://engine.example.com").expect("origin");
        assert!(origin.allows(&url("https://engine.example.com:443/app")));
        assert!(!origin.allows(&url("https://engine.example.com:8443/")));
        assert!(!origin.allows(&url("http://engine.example.com/")));
    }
}
