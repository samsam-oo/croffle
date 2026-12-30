//! Which MCP endpoints the engine may contact, and a client pinned to the
//! addresses checked for one.
//!
//! By default an endpoint is an `https` URL whose host is public: a
//! public IP literal, or a dotted DNS name outside the local-only
//! namespaces. Its name is resolved once per operation, every address must
//! be public, and the client connects only to those addresses, so a later
//! answer of the name (DNS rebinding) is never used. The operator may list
//! exact URLs in [`ENDPOINTS_VAR`]; a listed URL may also be plain `http`
//! and reach private addresses, still pinned.
//!
//! A URL that carries or obtains an OAuth credential (an MCP endpoint
//! with a grant, or an OAuth URL) must also pass [`secure`]: `https`, or a
//! listed `http` URL whose host is a loopback IP literal or `localhost`
//! and that then reaches loopback addresses only.
//!
//! An outgoing webhook of a channel connection (see [`webhook`]) is always
//! public, never listed.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::LazyLock;

use url::{Host, Url};

use crate::Fault;
use crate::outbound::CONNECT_TIMEOUT;

/// Comma-separated URLs that may also be plain `http` or reach private
/// addresses. Read once per process.
pub(super) const ENDPOINTS_VAR: &str = "CROFFLE_MCP_ENDPOINTS";
/// Longest endpoint URL.
pub(super) const MAX_URL_BYTES: usize = 1024;
/// Most resolved addresses a client is pinned to.
const MAX_ADDRESSES: usize = 16;
/// Name suffixes that only ever name local hosts.
const LOCAL_NAMES: [&str; 5] = ["localhost", "local", "internal", "localdomain", "home.arpa"];

static LISTED: LazyLock<Listed> =
    LazyLock::new(|| Listed::parse(&std::env::var(ENDPOINTS_VAR).unwrap_or_default()));

/// The operator's exact endpoint list. Entries that are not a well-formed
/// endpoint URL (see [`check`]) are dropped; they could never match.
#[derive(Default)]
pub(crate) struct Listed(Vec<Url>);

impl Listed {
    /// A private endpoint the operator allowed for the original workspace
    /// can itself convey authority, even with no OAuth credential.
    pub(crate) fn for_pool(pool: &crate::db::PgPool) -> &'static Self {
        static PUBLIC_ONLY: Listed = Listed(Vec::new());
        if crate::accounts::member_id(pool).is_some() {
            &PUBLIC_ONLY
        } else {
            &LISTED
        }
    }

    pub(super) fn parse(text: &str) -> Self {
        Self(
            text.split(',')
                .map(str::trim)
                .filter(|entry| !entry.is_empty())
                .filter_map(|entry| Url::parse(entry).ok())
                .filter(|url| well_formed(url) && url.query().is_none())
                .collect(),
        )
    }

    /// Equal after URL normalization: scheme and host case, a default
    /// port, and an empty path do not matter; the path otherwise does.
    fn contains(&self, url: &Url) -> bool {
        self.0.iter().any(|listed| listed == url)
    }
}

/// How an endpoint may be reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reach {
    /// Public addresses only.
    Public,
    /// Listed by the operator: any unicast address.
    Listed,
    /// Listed plain `http` that carries a credential: loopback only.
    Loopback,
}

/// The parsed endpoint `url` and how it may be reached. [`Fault::Invalid`]
/// when it is longer than [`MAX_URL_BYTES`], holds whitespace, a control
/// character, or a credential, is not `http(s)`, has user info, a query, or
/// a fragment, or is neither listed nor `https` to a public-looking host.
pub(super) fn check(url: &str, listed: &Listed) -> Result<(Url, Reach), Fault> {
    let parsed = parse(url)?;
    crate::guard::check(url)?;
    if !well_formed(&parsed) || parsed.query().is_some() {
        return Err(Fault::Invalid);
    }
    if listed.contains(&parsed) {
        Ok((parsed, Reach::Listed))
    } else if public_https(&parsed) {
        Ok((parsed, Reach::Public))
    } else {
        Err(Fault::Invalid)
    }
}

/// The parsed webhook `url`, to be reached by [`Reach::Public`]. Unlike
/// [`check`] it may hold a credential and a query, since the whole URL is a
/// stored secret, and the operator's list does not apply.
pub(super) fn webhook(url: &str) -> Result<Url, Fault> {
    let parsed = parse(url)?;
    if well_formed(&parsed) && public_https(&parsed) {
        Ok(parsed)
    } else {
        Err(Fault::Invalid)
    }
}

/// `url` parsed: at most [`MAX_URL_BYTES`] without whitespace or control
/// characters, which the parser would drop.
fn parse(url: &str) -> Result<Url, Fault> {
    if url.len() > MAX_URL_BYTES
        || url
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
    {
        return Err(Fault::Invalid);
    }
    Url::parse(url).map_err(|_| Fault::Invalid)
}

/// `https` to a host that looks public.
fn public_https(url: &Url) -> bool {
    url.scheme() == "https"
        && match url.host() {
            Some(Host::Ipv4(ip)) => public_v4(ip),
            Some(Host::Ipv6(ip)) => public_v6(ip),
            Some(Host::Domain(name)) => public_name(name),
            None => false,
        }
}

/// How the checked `url`, reached by `reach`, may be reached carrying an
/// OAuth credential: `https` as checked, or listed `http` to a loopback IP
/// literal or `localhost` as [`Reach::Loopback`]. [`Fault::Invalid`] for
/// any other plain `http`.
pub(super) fn secure(url: &Url, reach: Reach) -> Result<Reach, Fault> {
    if url.scheme() == "https" {
        return Ok(reach);
    }
    let loopback = match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        Some(Host::Domain(name)) => name == "localhost",
        None => false,
    };
    if reach == Reach::Listed && loopback {
        Ok(Reach::Loopback)
    } else {
        Err(Fault::Invalid)
    }
}

/// An HTTP client for `url` that connects only to the addresses checked
/// here. A name is resolved once, within [`CONNECT_TIMEOUT`]; failing that
/// is [`Fault::Unavailable`]. Any address `reach` does not allow is
/// [`Fault::Forbidden`], and nothing is contacted.
pub(super) async fn client(url: &Url, reach: Reach) -> Result<reqwest::Client, Fault> {
    let builder = crate::outbound::builder()?.dns_resolver(Refuse);
    let builder = match url.host() {
        Some(Host::Ipv4(ip)) => {
            allow(IpAddr::V4(ip), reach)?;
            builder
        }
        Some(Host::Ipv6(ip)) => {
            allow(IpAddr::V6(ip), reach)?;
            builder
        }
        Some(Host::Domain(name)) => {
            let port = url.port_or_known_default().ok_or(Fault::Invalid)?;
            let found =
                tokio::time::timeout(CONNECT_TIMEOUT, tokio::net::lookup_host((name, port)))
                    .await
                    .map_err(|_| Fault::Unavailable)?
                    .map_err(|_| Fault::Unavailable)?;
            let mut pinned: Vec<SocketAddr> = Vec::new();
            for address in found {
                allow(address.ip(), reach)?;
                if pinned.len() < MAX_ADDRESSES && !pinned.contains(&address) {
                    pinned.push(address);
                }
            }
            if pinned.is_empty() {
                return Err(Fault::Unavailable);
            }
            builder.resolve_to_addrs(name, &pinned)
        }
        None => return Err(Fault::Invalid),
    };
    builder.build().map_err(|_| Fault::Unavailable)
}

/// `http(s)` with a host, within [`MAX_URL_BYTES`], without user info or a
/// fragment (also an empty one).
fn well_formed(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && url.as_str().len() <= MAX_URL_BYTES
}

fn allow(ip: IpAddr, reach: Reach) -> Result<(), Fault> {
    let allowed = match reach {
        Reach::Public => public(ip),
        Reach::Listed => !ip.is_unspecified() && !ip.is_multicast(),
        Reach::Loopback => ip.is_loopback(),
    };
    if allowed {
        Ok(())
    } else {
        Err(Fault::Forbidden)
    }
}

/// A dotted name outside the local-only namespaces. Where it resolves is
/// checked when connecting.
fn public_name(name: &str) -> bool {
    let name = name.strip_suffix('.').unwrap_or(name);
    name.contains('.')
        && !LOCAL_NAMES.iter().any(|local| {
            name == *local
                || name
                    .strip_suffix(local)
                    .is_some_and(|rest| rest.ends_with('.'))
        })
}

/// Globally reachable unicast: not this-network, private, shared (CGNAT),
/// loopback, link-local (cloud metadata), IETF protocol, documentation,
/// 6to4 relay, benchmarking, multicast, reserved, or broadcast.
pub(super) fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => public_v4(ip),
        IpAddr::V6(ip) => public_v6(ip),
    }
}

fn public_v4(ip: Ipv4Addr) -> bool {
    let reserved = matches!(
        ip.octets(),
        [0 | 10 | 127 | 224..=255, ..]
            | [100, 64..=127, ..]
            | [169, 254, ..]
            | [172, 16..=31, ..]
            | [192, 168, ..]
            | [192, 0, 0 | 2, _]
            | [192, 88, 99, _]
            | [198, 18 | 19, ..]
            | [198, 51, 100, _]
            | [203, 0, 113, _]
    );
    !reserved
}

/// Global unicast (`2000::/3`) outside the IETF protocol block (with
/// Teredo) and the documentation prefixes. IPv4-mapped, NAT64
/// (`64:ff9b::/96`), and 6to4 (`2002::/16`) addresses count as the IPv4
/// address they carry.
fn public_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return public_v4(v4);
    }
    let segments = ip.segments();
    let embedded = |high: u16, low: u16| {
        let [a, b] = high.to_be_bytes();
        let [c, d] = low.to_be_bytes();
        Ipv4Addr::new(a, b, c, d)
    };
    if segments[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        return public_v4(embedded(segments[6], segments[7]));
    }
    if segments[0] == 0x2002 {
        return public_v4(embedded(segments[1], segments[2]));
    }
    let reserved = matches!(
        (segments[0], segments[1]),
        (0x2001, 0..0x0200 | 0x0db8) | (0x3fff, 0..0x1000)
    );
    segments[0] & 0xe000 == 0x2000 && !reserved
}

/// The resolver behind the pinned names: refuses every other name, so the
/// client never resolves anything itself.
struct Refuse;

impl reqwest::dns::Resolve for Refuse {
    fn resolve(&self, _name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let refused: Result<reqwest::dns::Addrs, Box<dyn std::error::Error + Send + Sync>> =
            Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied).into());
        Box::pin(std::future::ready(refused))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().expect("test address parses")
    }

    #[test]
    fn only_globally_reachable_addresses_are_public() {
        for ok in [
            "1.1.1.1",
            "8.8.8.8",
            "100.63.255.255",
            "100.128.0.1",
            "172.32.0.1",
            "192.0.1.1",
            "198.20.0.1",
            "223.255.255.254",
            "2606:4700::1111",
            "2001:4860::8888",
            "64:ff9b::808:808",
            "2002:808:808::1",
            "::ffff:8.8.8.8",
        ] {
            assert!(public(ip(ok)), "{ok}");
        }
        for bad in [
            "0.0.0.0",
            "0.1.2.3",
            "10.1.2.3",
            "100.64.0.1",
            "127.0.0.1",
            "169.254.169.254",
            "172.16.0.1",
            "172.31.255.255",
            "192.0.0.8",
            "192.0.2.1",
            "192.88.99.1",
            "192.168.1.1",
            "198.18.0.1",
            "198.51.100.1",
            "203.0.113.7",
            "224.0.0.1",
            "240.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "::127.0.0.1",
            "::ffff:127.0.0.1",
            "::ffff:169.254.169.254",
            "64:ff9b::a00:1",
            "64:ff9b:1::1",
            "2002:a00:1::1",
            "2001::1",
            "2001:db8::1",
            "3fff::1",
            "fc00::1",
            "fd12:3456::1",
            "fe80::1",
            "fec0::1",
            "ff02::1",
            "100::1",
        ] {
            assert!(!public(ip(bad)), "{bad}");
        }
    }

    #[test]
    fn unlisted_endpoints_are_https_to_public_hosts() {
        let none = Listed::default();
        for ok in [
            "https://mcp.example.com/mcp",
            "https://mcp.example.com:8443/v1/mcp",
            "https://MCP.Example.com",
            "https://8.8.8.8/mcp",
            "https://[2606:4700::1111]/mcp",
        ] {
            assert_eq!(
                check(ok, &none).map(|(_, reach)| reach),
                Ok(Reach::Public),
                "{ok}"
            );
        }
        let long = format!("https://mcp.example.com/{}", "a".repeat(MAX_URL_BYTES));
        for bad in [
            "http://mcp.example.com/mcp",
            "ftp://mcp.example.com/mcp",
            "https://user@mcp.example.com/mcp",
            "https://user:pass@mcp.example.com/mcp",
            "https://mcp.example.com/mcp?",
            "https://mcp.example.com/mcp?a=b",
            "https://mcp.example.com/mcp#",
            "https://mcp.example.com/mcp#x",
            " https://mcp.example.com/mcp",
            "https://mcp.example.com/mcp\n",
            "https://mcp.exa\tmple.com/mcp",
            "https://127.0.0.1/mcp",
            "https://0x7f.1/mcp",
            "https://10.0.0.1/mcp",
            "https://[::1]/mcp",
            "https://[::ffff:10.0.0.1]/mcp",
            "https://169.254.169.254/latest",
            "https://203.0.113.7/mcp",
            "https://localhost/mcp",
            "https://localhost./mcp",
            "https://api.localhost/mcp",
            "https://printer.local/mcp",
            "https://db.internal/mcp",
            "https://router.home.arpa/mcp",
            "https://intranet/mcp",
            "https://mcp.example.com/ghp_0123456789abcdefghijklmnopqrstuvwxyzAB",
            long.as_str(),
            "not a url",
        ] {
            assert_eq!(
                check(bad, &none).map(|(_, reach)| reach),
                Err(Fault::Invalid),
                "{bad}"
            );
        }
    }

    #[test]
    fn webhooks_may_hold_secrets_but_only_reach_public_https() {
        for ok in [
            "https://hooks.example.com/T1/B2/ghp_0123456789abcdefghijklmnopqrstuvwxyzAB",
            "https://hooks.example.com:8443/run?sig=0123456789abcdef",
            "https://8.8.8.8/hook",
        ] {
            assert!(webhook(ok).is_ok(), "{ok}");
        }
        for bad in [
            "http://hooks.example.com/x",
            "http://127.0.0.1:8080/x",
            "https://user:pass@hooks.example.com/x",
            "https://hooks.example.com/x#y",
            "https://hooks.example.com/x\n",
            "https://127.0.0.1/x",
            "https://[::ffff:10.0.0.1]/x",
            "https://169.254.169.254/latest",
            "https://db.internal/x",
            "https://intranet/x",
            "",
        ] {
            assert_eq!(webhook(bad).err(), Some(Fault::Invalid), "{bad}");
        }
    }

    #[test]
    fn listed_endpoints_match_exactly_after_normalization() {
        let listed = Listed::parse(
            " http://127.0.0.1:8080/mcp , HTTP://Tools.Internal:80/v1,,https://u:p@x.example/,http://10.0.0.2/q?x=1,nonsense",
        );
        assert_eq!(listed.0.len(), 2);
        for ok in [
            "http://127.0.0.1:8080/mcp",
            "http://tools.internal/v1",
            "http://TOOLS.internal:80/v1",
        ] {
            assert_eq!(
                check(ok, &listed).map(|(_, reach)| reach),
                Ok(Reach::Listed),
                "{ok}"
            );
        }
        for bad in [
            "http://127.0.0.1:8080/mcp/",
            "http://127.0.0.1:8080/MCP",
            "http://127.0.0.1:8081/mcp",
            "https://127.0.0.1:8080/mcp",
            "http://tools.internal/v1/",
            "http://10.0.0.2/q?x=1",
        ] {
            assert_eq!(
                check(bad, &listed).map(|(_, reach)| reach),
                Err(Fault::Invalid),
                "{bad}"
            );
        }
    }

    #[tokio::test]
    async fn nonpublic_resolutions_are_refused_before_connecting() {
        let parsed = |text: &str| Url::parse(text).expect("test URL parses");
        for url in [
            "https://127.0.0.1/mcp",
            "https://[::1]/mcp",
            "https://localhost/mcp",
        ] {
            assert_eq!(
                client(&parsed(url), Reach::Public).await.err(),
                Some(Fault::Forbidden),
                "{url}"
            );
        }
        assert!(
            client(&parsed("http://127.0.0.1:9/mcp"), Reach::Listed)
                .await
                .is_ok()
        );
        assert_eq!(
            client(&parsed("http://0.0.0.0:9/mcp"), Reach::Listed)
                .await
                .err(),
            Some(Fault::Forbidden)
        );
        for url in ["http://127.0.0.1:9/mcp", "http://[::1]:9/mcp"] {
            assert!(client(&parsed(url), Reach::Loopback).await.is_ok(), "{url}");
        }
        for url in ["http://10.0.0.2:9/mcp", "https://8.8.8.8/mcp"] {
            assert_eq!(
                client(&parsed(url), Reach::Loopback).await.err(),
                Some(Fault::Forbidden),
                "{url}"
            );
        }
    }

    #[test]
    fn credentials_need_https_or_listed_loopback_http() {
        let listed = Listed::parse(
            "http://127.0.0.1:8080/mcp,http://[::1]:8080/mcp,http://localhost:8080/token,\
             http://tools.internal/mcp,http://10.0.0.2/mcp,https://10.0.0.3/mcp",
        );
        let reach = |url: &str| check(url, &listed).and_then(|(url, reach)| secure(&url, reach));
        assert_eq!(reach("https://auth.example.com/token"), Ok(Reach::Public));
        assert_eq!(reach("https://10.0.0.3/mcp"), Ok(Reach::Listed));
        for loopback in [
            "http://127.0.0.1:8080/mcp",
            "http://[::1]:8080/mcp",
            "http://localhost:8080/token",
        ] {
            assert_eq!(reach(loopback), Ok(Reach::Loopback), "{loopback}");
        }
        for bad in [
            "http://tools.internal/mcp",
            "http://10.0.0.2/mcp",
            "http://localhost:8080/other",
            "http://auth.example.com/token",
        ] {
            assert_eq!(reach(bad), Err(Fault::Invalid), "{bad}");
        }
    }
}
