//! Network admission policy applied to every request before routing.
//!
//! The engine admits a request only when the address it is acting for is
//! allowed:
//!
//! - **Address policy.** By default only loopback, RFC 1918 private IPv4,
//!   IPv4 link-local (RFC 3927), IPv6 unique local (RFC 4193), and IPv6
//!   link-local addresses are allowed. `CROFFLE_ALLOW_PUBLIC=1` also allows
//!   public addresses. IPv4-mapped IPv6 addresses are classified as the IPv4
//!   address they carry.
//!   Unspecified, multicast, and broadcast addresses are never allowed.
//! - **Public hooks.** `CROFFLE_PUBLIC_HOOKS=1`, which needs trusted proxy
//!   mode, also allows a public client for one kind of request: a `POST` of
//!   exactly `/hooks/<32 lowercase hex digits>` without a query that the
//!   proxy states the client sent over HTTPS. The proxy itself, and every
//!   other request, stay under the address policy.
//! - **Direct mode** (neither proxy configured): the TCP peer is the client.
//!   Forwarding headers are never trusted.
//! - **Keyed proxy mode** (`CROFFLE_PROXY_KEY` set): a request from the
//!   proxy proves itself with exactly one `X-Croffle-Proxy-Key` header equal
//!   to the key and names the client in exactly one `X-Forwarded-For` header
//!   holding one bare IP address. Both the proxy (TCP peer) and the client
//!   must pass the address policy, public hooks aside. Without the proof only
//!   a loopback peer without forwarding headers is admitted, so the local
//!   health check keeps working and nothing else bypasses the proxy.
//! - **Traefik mode** (`CROFFLE_TRAEFIK_HOST` set): the network, not a
//!   key, is the trust boundary. Only trusted workloads may reach the
//!   listener. The outermost proxy must sanitize forwarding headers. A
//!   private peer must report the configured host, one consistent client
//!   address and TLS. Only a bare loopback `GET /healthz` may bypass it.
//!
//! `Forwarded` is always denied, `X-Real-IP` outside Traefik too. Every
//! denial looks the same to the client. Admitted requests carry a
//! [`ClientAddr`] extension and no longer contain the proof or forwarding
//! headers, so handlers and logs cannot see the key or trust a forwarded
//! value by accident.

use std::ffi::OsString;
use std::fmt;
use std::net::IpAddr;

use axum::http::header::{self, HeaderName, HeaderValue};
use axum::http::{HeaderMap, Method, Uri};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use subtle::ConstantTimeEq;

use crate::config::{ConfigError, read_var};

/// Allows public clients when set to `1`, but never a public Traefik peer.
pub const ALLOW_PUBLIC: &str = "CROFFLE_ALLOW_PUBLIC";
/// Variable that allows public clients to deliver webhooks over HTTPS
/// through the trusted proxy when set to `1`; needs [`PROXY_KEY`] or [`TRAEFIK_HOST`].
pub const PUBLIC_HOOKS: &str = "CROFFLE_PUBLIC_HOOKS";
/// Variable holding the shared proxy key: 64 hexadecimal characters.
pub const PROXY_KEY: &str = "CROFFLE_PROXY_KEY";
/// Bare DNS hostname for direct Traefik ingress, exclusive with [`PROXY_KEY`].
pub const TRAEFIK_HOST: &str = "CROFFLE_TRAEFIK_HOST";
/// Header in which the trusted proxy presents [`PROXY_KEY`].
pub const PROXY_KEY_HEADER: HeaderName = HeaderName::from_static("x-croffle-proxy-key");
/// Header in which the trusted proxy names the client address.
pub const FORWARDED_FOR_HEADER: HeaderName = HeaderName::from_static("x-forwarded-for");

const FLAG_MAX_LEN: usize = 8;
const HOST_MAX_LEN: usize = 253;
const HOOK_ID_DIGITS: usize = 32;
const PROXY_KEY_BYTES: usize = 32;
const PROXY_KEY_HEX_LEN: usize = PROXY_KEY_BYTES * 2;
const X_REAL_IP: HeaderName = HeaderName::from_static("x-real-ip");
const X_FORWARDED_HOST: HeaderName = HeaderName::from_static("x-forwarded-host");
const X_FORWARDED_PROTO: HeaderName = HeaderName::from_static("x-forwarded-proto");

#[derive(Clone)]
enum Proxy {
    Key(ProxyKey),
    Traefik(String),
}

impl fmt::Debug for Proxy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Key(_) => "Key(<redacted>)",
            Self::Traefik(_) => "Traefik(<redacted>)",
        })
    }
}

/// Validated admission policy.
#[derive(Clone, Debug, Default)]
pub struct IngressPolicy {
    allow_public: bool,
    public_hooks: bool,
    proxy: Option<Proxy>,
}

impl IngressPolicy {
    /// Reads [`ALLOW_PUBLIC`], [`PUBLIC_HOOKS`], [`PROXY_KEY`] and [`TRAEFIK_HOST`].
    /// Defaults to private addresses only and direct mode. Public hooks
    /// require a proxy to establish HTTPS.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<OsString>) -> Result<Self, ConfigError> {
        let allow_public = flag(&lookup, ALLOW_PUBLIC)?;
        let public_hooks = flag(&lookup, PUBLIC_HOOKS)?;
        let key = read_var(&lookup, PROXY_KEY, PROXY_KEY_HEX_LEN)?;
        let host = read_var(&lookup, TRAEFIK_HOST, HOST_MAX_LEN)?;
        let proxy = match (key, host) {
            (Some(_), Some(_)) => {
                return Err(ConfigError::Invalid {
                    name: TRAEFIK_HOST,
                    reason: "cannot be combined with CROFFLE_PROXY_KEY",
                });
            }
            (Some(raw), None) => {
                let key = ProxyKey::from_hex(raw.as_bytes()).ok_or(ConfigError::Invalid {
                    name: PROXY_KEY,
                    reason: "expected exactly 64 hexadecimal characters",
                })?;
                Some(Proxy::Key(key))
            }
            (None, Some(host)) => {
                if !dns_hostname(&host) {
                    return Err(ConfigError::Invalid {
                        name: TRAEFIK_HOST,
                        reason: "expected one bare ASCII DNS hostname",
                    });
                }
                Some(Proxy::Traefik(host))
            }
            (None, None) if public_hooks => {
                return Err(ConfigError::Invalid {
                    name: PUBLIC_HOOKS,
                    reason: "needs CROFFLE_PROXY_KEY or CROFFLE_TRAEFIK_HOST",
                });
            }
            (None, None) => None,
        };
        Ok(Self {
            allow_public,
            public_hooks,
            proxy,
        })
    }

    /// Whether public addresses are allowed.
    pub fn allow_public(&self) -> bool {
        self.allow_public
    }

    /// Whether trusted proxy mode is configured.
    pub fn trusts_proxy(&self) -> bool {
        self.proxy.is_some()
    }

    /// Decides whether a `method` request for `uri` from TCP peer `peer`
    /// with `headers` is admitted. On success the proof and forwarding
    /// headers are removed from `headers` and the client the request acts
    /// for is returned.
    pub fn admit(
        &self,
        peer: IpAddr,
        method: &Method,
        uri: &Uri,
        headers: &mut HeaderMap,
    ) -> Result<ClientAddr, Denial> {
        let peer = peer.to_canonical();
        let traefik = matches!(self.proxy, Some(Proxy::Traefik(_)));
        let allowed = if traefik {
            is_private(peer)
        } else {
            self.allows(peer)
        };
        if !allowed {
            return Err(Denial::PeerNotAllowed);
        }
        if headers.contains_key(header::FORWARDED) || (!traefik && headers.contains_key(X_REAL_IP))
        {
            return Err(Denial::ForwardedUnverified);
        }
        let proof = single(headers, &PROXY_KEY_HEADER).map_err(|()| Denial::ProofInvalid)?;
        let client = match (&self.proxy, proof) {
            (Some(Proxy::Key(key)), Some(proof)) => {
                if !key.matches(proof.as_bytes()) {
                    return Err(Denial::ProofInvalid);
                }
                self.forwarded(method, uri, headers, None)?
            }
            (_, Some(_)) => return Err(Denial::ProofNotConfigured),
            (Some(Proxy::Traefik(host)), None) => {
                if peer.is_loopback()
                    && method == Method::GET
                    && uri.authority().is_none()
                    && uri.path() == "/healthz"
                    && uri.query().is_none()
                    && !headers.contains_key(header::UPGRADE)
                    && !headers.keys().any(traefik_header)
                {
                    return Ok(ClientAddr::direct(peer));
                }
                let client = self.forwarded(method, uri, headers, Some(host))?;
                headers.retain(|name, _| !traefik_header(name));
                return Ok(client);
            }
            (_, None) => {
                if headers.contains_key(FORWARDED_FOR_HEADER) {
                    return Err(Denial::ForwardedUnverified);
                }
                if self.trusts_proxy() && !peer.is_loopback() {
                    return Err(Denial::ProofRequired);
                }
                ClientAddr::direct(peer)
            }
        };
        for name in [
            PROXY_KEY_HEADER,
            FORWARDED_FOR_HEADER,
            X_FORWARDED_HOST,
            X_FORWARDED_PROTO,
        ] {
            headers.remove(name);
        }
        Ok(client)
    }

    fn forwarded(
        &self,
        method: &Method,
        uri: &Uri,
        headers: &HeaderMap,
        traefik_host: Option<&str>,
    ) -> Result<ClientAddr, Denial> {
        let ip = forwarded_ip(headers, &FORWARDED_FOR_HEADER)?;
        let allowed = self.allows(ip);
        if !(allowed
            || (self.public_hooks
                && usable(ip)
                && method == Method::POST
                && uri.query().is_none()
                && is_hook(uri.path())))
        {
            return Err(Denial::ClientNotAllowed);
        }
        let https = if let Some(host) = traefik_host {
            validate_traefik(headers, host, ip, method)?;
            true
        } else {
            match single(headers, &X_FORWARDED_PROTO) {
                Ok(None) => false,
                Ok(Some(value)) if value == "http" => false,
                Ok(Some(value)) if value == "https" => true,
                _ => return Err(Denial::ForwardedInvalid),
            }
        };
        if !allowed && !https {
            return Err(Denial::ClientNotAllowed);
        }
        Ok(ClientAddr {
            ip,
            via_proxy: true,
            https,
        })
    }

    /// Address policy for an already canonical address.
    fn allows(&self, ip: IpAddr) -> bool {
        usable(ip) && (self.allow_public || is_private(ip))
    }
}

/// Only ASCII hostname labels, and no IP literal or numeric URL shortcut.
fn dns_hostname(host: &str) -> bool {
    host.split('.').all(|label| {
        (1..=63).contains(&label.len())
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    }) && matches!(url::Host::parse(host), Ok(url::Host::Domain(_)))
}

fn traefik_header(name: &HeaderName) -> bool {
    *name == X_REAL_IP || name.as_str().starts_with("x-forwarded-")
}

fn validate_traefik(
    headers: &HeaderMap,
    host: &str,
    ip: IpAddr,
    method: &Method,
) -> Result<(), Denial> {
    for name in [&header::HOST, &X_FORWARDED_HOST] {
        let value = required(headers, name)?;
        if !value.as_bytes().eq_ignore_ascii_case(host.as_bytes()) {
            return Err(Denial::ForwardedInvalid);
        }
    }
    if forwarded_ip(headers, &X_REAL_IP)? != ip {
        return Err(Denial::ForwardedInvalid);
    }
    match required(headers, &X_FORWARDED_PROTO)?.as_bytes() {
        b"https" => Ok(()),
        b"wss" if method == Method::GET && websocket_upgrade(headers) => Ok(()),
        _ => Err(Denial::ForwardedInvalid),
    }
}

fn websocket_upgrade(headers: &HeaderMap) -> bool {
    required(headers, &header::UPGRADE)
        .is_ok_and(|v| v.as_bytes().eq_ignore_ascii_case(b"websocket"))
        && required(headers, &header::CONNECTION).is_ok_and(|v| {
            v.as_bytes()
                .split(|&b| b == b',')
                .any(|token| token.trim_ascii().eq_ignore_ascii_case(b"upgrade"))
        })
        && required(headers, &header::SEC_WEBSOCKET_VERSION).is_ok_and(|v| v == "13")
        && required(headers, &header::SEC_WEBSOCKET_KEY)
            .is_ok_and(|v| matches!(STANDARD.decode_slice(v.as_bytes(), &mut [0; 16]), Ok(16)))
}

/// The strict `0` or `1` of variable `name`; unset is `0`.
fn flag(
    lookup: &impl Fn(&str) -> Option<OsString>,
    name: &'static str,
) -> Result<bool, ConfigError> {
    match read_var(lookup, name, FLAG_MAX_LEN)?.as_deref() {
        None | Some("0") => Ok(false),
        Some("1") => Ok(true),
        Some(_) => Err(ConfigError::Invalid {
            name,
            reason: "expected 0 or 1",
        }),
    }
}

/// Whether `path` is exactly `/hooks/<connection ID>`, an ID being 32
/// lowercase hex digits.
pub(crate) fn is_hook(path: &str) -> bool {
    path.strip_prefix("/hooks/").is_some_and(|id| {
        id.len() == HOOK_ID_DIGITS
            && id
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    })
}

/// Whether a canonical address can be a client's at all: not unspecified,
/// multicast, or broadcast.
fn usable(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => !(v4.is_unspecified() || v4.is_multicast() || v4.is_broadcast()),
        IpAddr::V6(v6) => !(v6.is_unspecified() || v6.is_multicast()),
    }
}

/// Whether a canonical address is loopback, private IPv4, link-local, or
/// IPv6 unique local.
fn is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => v6.is_loopback() || v6.is_unique_local() || v6.is_unicast_link_local(),
    }
}

/// The only value of header `name`: `Ok(None)` when absent, `Err` when it
/// occurs more than once.
fn single<'a>(headers: &'a HeaderMap, name: &HeaderName) -> Result<Option<&'a HeaderValue>, ()> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(());
    }
    Ok(first)
}

fn required<'a>(headers: &'a HeaderMap, name: &HeaderName) -> Result<&'a HeaderValue, Denial> {
    single(headers, name)
        .ok()
        .flatten()
        .ok_or(Denial::ForwardedInvalid)
}

/// One bare IP address: no list, port, brackets, zone, or whitespace.
fn forwarded_ip(headers: &HeaderMap, name: &HeaderName) -> Result<IpAddr, Denial> {
    required(headers, name)?
        .to_str()
        .ok()
        .and_then(|s| s.parse::<IpAddr>().ok())
        .map(|ip| ip.to_canonical())
        .ok_or(Denial::ForwardedInvalid)
}

/// The shared proxy key. Never printed.
#[derive(Clone)]
struct ProxyKey([u8; PROXY_KEY_BYTES]);

impl ProxyKey {
    fn from_hex(hex: &[u8]) -> Option<Self> {
        decode_hex(hex).map(Self)
    }

    /// Compares a presented proof with the key in constant time.
    fn matches(&self, proof: &[u8]) -> bool {
        let Some(presented) = decode_hex(proof) else {
            return false;
        };
        self.0[..].ct_eq(&presented[..]).into()
    }
}

fn decode_hex(hex: &[u8]) -> Option<[u8; PROXY_KEY_BYTES]> {
    if hex.len() != PROXY_KEY_HEX_LEN {
        return None;
    }
    let mut bytes = [0_u8; PROXY_KEY_BYTES];
    for (byte, [high, low]) in bytes.iter_mut().zip(hex.as_chunks::<2>().0) {
        *byte = (nibble(*high)? << 4) | nibble(*low)?;
    }
    Some(bytes)
}

fn nibble(digit: u8) -> Option<u8> {
    match digit {
        b'0'..=b'9' => Some(digit - b'0'),
        b'a'..=b'f' => Some(digit - b'a' + 10),
        b'A'..=b'F' => Some(digit - b'A' + 10),
        _ => None,
    }
}

/// The admitted client, attached to every admitted request as an extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientAddr {
    ip: IpAddr,
    via_proxy: bool,
    https: bool,
}

impl ClientAddr {
    fn direct(ip: IpAddr) -> Self {
        Self {
            ip,
            via_proxy: false,
            https: false,
        }
    }

    /// Client address: the forwarded address in trusted proxy mode,
    /// otherwise the TCP peer. IPv4-mapped IPv6 is reported as IPv4.
    pub fn ip(&self) -> IpAddr {
        self.ip
    }

    /// Whether the client meets the default local-network address policy.
    pub(crate) fn is_local(&self) -> bool {
        is_private(self.ip)
    }

    /// Whether the address came from the trusted proxy.
    pub fn via_proxy(&self) -> bool {
        self.via_proxy
    }

    /// Whether the client reached the trusted proxy over HTTPS, as stated by
    /// the proxy's `X-Forwarded-Proto`. Always `false` in direct mode, where
    /// the engine serves plain HTTP and forwarded values are not trusted.
    pub fn https(&self) -> bool {
        self.https
    }
}

/// Why a request was denied. Logged as a category only; the client always
/// gets the same response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Denial {
    /// The TCP peer fails the address policy.
    PeerNotAllowed,
    /// Trusted proxy mode, a non-loopback peer, and no proof.
    ProofRequired,
    /// A duplicate, malformed, or wrong proof.
    ProofInvalid,
    /// A proof although no proxy key is configured.
    ProofNotConfigured,
    /// A forwarding header this proxy mode cannot trust.
    ForwardedUnverified,
    /// Missing, duplicate, malformed, or inconsistent proxy headers.
    ForwardedInvalid,
    /// The forwarded client fails the address policy.
    ClientNotAllowed,
}

impl Denial {
    /// Stable category for logs.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PeerNotAllowed => "peer_not_allowed",
            Self::ProofRequired => "proof_required",
            Self::ProofInvalid => "proof_invalid",
            Self::ProofNotConfigured => "proof_not_configured",
            Self::ForwardedUnverified => "forwarded_unverified",
            Self::ForwardedInvalid => "forwarded_invalid",
            Self::ClientNotAllowed => "client_not_allowed",
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, Ipv6Addr};

    use super::*;

    const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const OTHER_KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdee";

    fn policy(vars: &[(&str, &str)]) -> Result<IngressPolicy, ConfigError> {
        IngressPolicy::from_lookup(|name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| OsString::from(*value))
        })
    }

    fn direct() -> IngressPolicy {
        IngressPolicy::default()
    }

    fn proxied() -> IngressPolicy {
        policy(&[(PROXY_KEY, KEY)]).expect("valid key")
    }

    fn public_proxied() -> IngressPolicy {
        policy(&[(PROXY_KEY, KEY), (ALLOW_PUBLIC, "1")]).expect("valid policy")
    }

    fn v4(a: u8, b: u8, c: u8, d: u8) -> IpAddr {
        IpAddr::V4(Ipv4Addr::new(a, b, c, d))
    }

    fn v6(segments: [u16; 8]) -> IpAddr {
        let [a, b, c, d, e, f, g, h] = segments;
        IpAddr::V6(Ipv6Addr::new(a, b, c, d, e, f, g, h))
    }

    fn mapped(ip: Ipv4Addr) -> IpAddr {
        IpAddr::V6(ip.to_ipv6_mapped())
    }

    fn headers(pairs: &[(&HeaderName, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.append(
                (*name).clone(),
                HeaderValue::from_str(value).expect("valid header value"),
            );
        }
        map
    }

    fn admit(
        policy: &IngressPolicy,
        peer: IpAddr,
        pairs: &[(&HeaderName, &str)],
    ) -> Result<ClientAddr, Denial> {
        policy.admit(
            peer,
            &Method::GET,
            &Uri::from_static("/"),
            &mut headers(pairs),
        )
    }

    fn loopback() -> IpAddr {
        v4(127, 0, 0, 1)
    }

    fn proxy_peer() -> IpAddr {
        v4(172, 18, 0, 3)
    }

    fn admit_forwarded(policy: &IngressPolicy, client: &str) -> Result<ClientAddr, Denial> {
        admit(
            policy,
            proxy_peer(),
            &[(&PROXY_KEY_HEADER, KEY), (&FORWARDED_FOR_HEADER, client)],
        )
    }

    #[test]
    fn config_accepts_only_strict_values() {
        let default = policy(&[]).expect("unset is valid");
        assert!(!default.allow_public() && !default.trusts_proxy());
        assert!(!policy(&[(ALLOW_PUBLIC, "0")]).expect("0").allow_public());
        assert!(policy(&[(ALLOW_PUBLIC, "1")]).expect("1").allow_public());
        for bad in ["true", "yes", "2", " ", "-", " 1", "1 ", "01", "on"] {
            assert_eq!(
                policy(&[(ALLOW_PUBLIC, bad)]).map(|_| ()),
                Err(ConfigError::Invalid {
                    name: ALLOW_PUBLIC,
                    reason: "expected 0 or 1"
                }),
                "{bad}"
            );
        }
        assert_eq!(
            policy(&[(ALLOW_PUBLIC, "000000001")]).map(|_| ()),
            Err(ConfigError::TooLong {
                name: ALLOW_PUBLIC,
                max_len: FLAG_MAX_LEN
            })
        );
        assert_eq!(
            policy(&[(ALLOW_PUBLIC, "")]).map(|_| ()),
            Err(ConfigError::Empty { name: ALLOW_PUBLIC })
        );

        assert!(proxied().trusts_proxy());
        assert!(policy(&[(PROXY_KEY, &KEY.to_ascii_uppercase())]).is_ok());

        assert!(policy(&[(PUBLIC_HOOKS, "0")]).is_ok());
        assert!(policy(&[(PROXY_KEY, KEY), (PUBLIC_HOOKS, "1")]).is_ok());
        for (vars, reason) in [
            (
                &[(PUBLIC_HOOKS, "1")][..],
                "needs CROFFLE_PROXY_KEY or CROFFLE_TRAEFIK_HOST",
            ),
            (
                &[(PROXY_KEY, KEY), (PUBLIC_HOOKS, "true")][..],
                "expected 0 or 1",
            ),
        ] {
            assert_eq!(
                policy(vars).map(|_| ()),
                Err(ConfigError::Invalid {
                    name: PUBLIC_HOOKS,
                    reason
                })
            );
        }
    }

    #[test]
    fn public_hooks_open_only_https_deliveries_through_the_proxy() {
        let hooks = policy(&[(PROXY_KEY, KEY), (PUBLIC_HOOKS, "1")]).expect("valid policy");
        let public = "203.0.113.7";
        let path = format!("/hooks/{}", "0a".repeat(16));
        let send = |policy: &IngressPolicy, peer, method: Method, target: &str, client, proto| {
            policy.admit(
                peer,
                &method,
                &target.parse().expect("valid target"),
                &mut headers(&[
                    (&PROXY_KEY_HEADER, KEY),
                    (&FORWARDED_FOR_HEADER, client),
                    (&X_FORWARDED_PROTO, proto),
                ]),
            )
        };
        let deliver = |target: &str, client, proto| {
            send(&hooks, proxy_peer(), Method::POST, target, client, proto)
        };
        assert_eq!(
            deliver(&path, public, "https"),
            Ok(ClientAddr {
                ip: v4(203, 0, 113, 7),
                via_proxy: true,
                https: true,
            })
        );
        let denied = Err(Denial::ClientNotAllowed);
        assert_eq!(deliver(&path, public, "http"), denied);
        assert_eq!(deliver(&path, "0.0.0.0", "https"), denied);
        for target in [
            "/".to_owned(),
            "/api/pair".to_owned(),
            "/hooks/".to_owned(),
            path.to_ascii_uppercase(),
            path.replace('a', "A"),
            path[..path.len() - 1].to_owned(),
            format!("{path}0"),
            format!("{path}/"),
            format!("{path}?x=1"),
            format!("/{path}"),
            format!("/hooks/../{path}"),
            path.replacen("0a", "%30a", 1),
        ] {
            assert_eq!(deliver(&target, public, "https"), denied, "{target}");
        }
        for method in [Method::GET, Method::HEAD, Method::PUT, Method::OPTIONS] {
            assert_eq!(
                send(&hooks, proxy_peer(), method, &path, public, "https"),
                denied
            );
        }
        // The flag is off by default, never opens the listener to a public
        // peer, and leaves private clients as they are.
        let post = Method::POST;
        assert_eq!(
            send(
                &proxied(),
                proxy_peer(),
                post.clone(),
                &path,
                public,
                "https"
            ),
            denied
        );
        assert_eq!(
            send(&hooks, v4(198, 51, 100, 4), post, &path, public, "https"),
            Err(Denial::PeerNotAllowed)
        );
        let lan = private_v4(0, 1).to_string();
        assert!(deliver(&path, &lan, "http").is_ok());
        assert!(deliver("/api/pair", &lan, "http").is_ok());
    }

    #[test]
    fn malformed_proxy_keys_fail_without_echoing() {
        let cases = [
            KEY[..63].to_owned(),
            format!("{}g", &KEY[..63]),
            format!("{} ", &KEY[..63]),
            format!("0x{}", &KEY[..62]),
            format!("{KEY}0"),
            String::new(),
        ];
        for bad in cases {
            let err = policy(&[(PROXY_KEY, &bad)]).expect_err("rejected key");
            assert_eq!(err.variable(), PROXY_KEY);
            let shown = format!("{err} {err:?}");
            assert!(bad.len() < 8 || !shown.contains(&bad[..8]), "{shown}");
        }
    }

    #[test]
    fn debug_output_redacts_the_key() {
        let shown = format!("{:?}", proxied());
        assert!(!shown.contains(&KEY[..8]), "{shown}");
        assert!(shown.contains("<redacted>"), "{shown}");
    }

    #[test]
    fn private_range_boundaries() {
        let allowed = [
            v4(127, 0, 0, 0),
            v4(127, 255, 255, 255),
            v4(10, 0, 0, 0),
            v4(10, 255, 255, 255),
            v4(172, 16, 0, 0),
            v4(172, 31, 255, 255),
            v4(192, 168, 0, 0),
            v4(192, 168, 255, 255),
            v4(169, 254, 0, 0),
            v4(169, 254, 255, 255),
            IpAddr::V6(Ipv6Addr::LOCALHOST),
            v6([0xfc00, 0, 0, 0, 0, 0, 0, 0]),
            v6([
                0xfdff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff,
            ]),
            v6([0xfe80, 0, 0, 0, 0, 0, 0, 0]),
            v6([
                0xfebf, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff,
            ]),
        ];
        let public = [
            v4(126, 255, 255, 255),
            v4(128, 0, 0, 0),
            v4(9, 255, 255, 255),
            v4(11, 0, 0, 0),
            v4(172, 15, 255, 255),
            v4(172, 32, 0, 0),
            v4(192, 167, 255, 255),
            v4(192, 169, 0, 0),
            v4(169, 253, 255, 255),
            v4(169, 255, 0, 0),
            v4(100, 64, 0, 1),
            v4(192, 0, 2, 1),
            v6([
                0xfbff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff,
            ]),
            v6([0xfe00, 0, 0, 0, 0, 0, 0, 0]),
            v6([0xfec0, 0, 0, 0, 0, 0, 0, 0]),
            v6([0x2001, 0xdb8, 0, 0, 0, 0, 0, 1]),
            v6([0, 0, 0, 0, 0, 0, 0, 2]),
            // IPv4-compatible (not mapped) addresses are not unwrapped.
            v6([0, 0, 0, 0, 0, 0, 0x7f00, 1]),
            v6([0, 0, 0, 0, 0, 0, 0x0a00, 1]),
        ];
        let never = [
            v4(0, 0, 0, 0),
            v4(255, 255, 255, 255),
            v4(224, 0, 0, 1),
            IpAddr::V6(Ipv6Addr::UNSPECIFIED),
            v6([0xff02, 0, 0, 0, 0, 0, 0, 1]),
            mapped(Ipv4Addr::UNSPECIFIED),
        ];
        let open = policy(&[(ALLOW_PUBLIC, "1")]).expect("valid");
        for ip in allowed {
            assert_eq!(
                admit(&direct(), ip, &[]),
                Ok(ClientAddr {
                    ip,
                    via_proxy: false,
                    https: false,
                }),
                "{ip}"
            );
            if let IpAddr::V4(v4) = ip {
                let as_mapped = admit(&direct(), mapped(v4), &[]);
                assert_eq!(
                    as_mapped,
                    Ok(ClientAddr {
                        ip,
                        via_proxy: false,
                        https: false,
                    }),
                    "{ip}"
                );
            }
        }
        for ip in public {
            assert_eq!(
                admit(&direct(), ip, &[]),
                Err(Denial::PeerNotAllowed),
                "{ip}"
            );
            assert!(admit(&open, ip, &[]).is_ok(), "{ip}");
            if let IpAddr::V4(v4) = ip {
                assert_eq!(
                    admit(&direct(), mapped(v4), &[]),
                    Err(Denial::PeerNotAllowed),
                    "{ip}"
                );
            }
        }
        for ip in never {
            assert_eq!(
                admit(&direct(), ip, &[]),
                Err(Denial::PeerNotAllowed),
                "{ip}"
            );
            assert_eq!(admit(&open, ip, &[]), Err(Denial::PeerNotAllowed), "{ip}");
        }
    }

    /// Private test addresses are built, never written as literals.
    fn private_v4(c: u8, d: u8) -> Ipv4Addr {
        Ipv4Addr::new(10, 0, c, d)
    }

    fn ula() -> Ipv6Addr {
        Ipv6Addr::new(0xfd00, 0, 0, 0, 0, 0, 0, 1)
    }

    const DOMAIN: &str = "Engine.Example.com";

    fn traefik() -> IngressPolicy {
        policy(&[(TRAEFIK_HOST, DOMAIN)]).expect("valid host")
    }

    fn traefik_headers(client: &str) -> HeaderMap {
        headers(&[
            (&header::HOST, "engine.example.com"),
            (&X_FORWARDED_HOST, "ENGINE.EXAMPLE.COM"),
            (&X_FORWARDED_PROTO, "https"),
            (&X_REAL_IP, client),
            (&FORWARDED_FOR_HEADER, client),
        ])
    }

    #[test]
    fn traefik_requires_one_bare_dns_hostname_and_no_proxy_key() {
        assert!(traefik().trusts_proxy());
        assert!(!format!("{:?}", traefik()).contains(DOMAIN));
        let conflict = policy(&[(TRAEFIK_HOST, DOMAIN), (PROXY_KEY, KEY)]).expect_err("exclusive");
        assert_eq!(conflict.variable(), TRAEFIK_HOST);
        assert!(!format!("{conflict} {conflict:?}").contains(KEY));

        let label = "a".repeat(63);
        let longest = format!("{label}.{label}.{label}.{}", "b".repeat(61));
        assert!(policy(&[(TRAEFIK_HOST, &longest)]).is_ok());
        for bad in [
            "",
            ".example.com",
            "example.com.",
            "engine..example.com",
            "-a.example.com",
            "a-.example.com",
            "a_b.example.com",
            "é.example.com",
            "*.example.com",
            "https://example.com",
            "example.com:443",
            "example.com/path",
            "example.com,example.org",
            "example.com ",
            "192.0.2.1",
            "127.1",
            "::1",
            &format!("{label}0.example.com"),
            &format!("{longest}0"),
        ] {
            let err = policy(&[(TRAEFIK_HOST, bad)]).expect_err("invalid host");
            assert_eq!(err.variable(), TRAEFIK_HOST, "{bad}");
        }
    }

    #[test]
    fn traefik_limits_the_peer_even_when_public_clients_are_enabled() {
        let open = policy(&[(TRAEFIK_HOST, DOMAIN), (ALLOW_PUBLIC, "1")]).expect("open");
        let send = |policy: &IngressPolicy, peer, client: &str| {
            policy.admit(
                peer,
                &Method::GET,
                &Uri::from_static("/"),
                &mut traefik_headers(client),
            )
        };
        let public = Ipv4Addr::new(203, 0, 113, 7);
        let client = public.to_ipv6_mapped().to_string();
        assert_eq!(
            send(&traefik(), proxy_peer(), &client),
            Err(Denial::ClientNotAllowed)
        );
        for peer in [proxy_peer(), IpAddr::V6(ula()), mapped(private_v4(0, 2))] {
            assert_eq!(
                send(&open, peer, &client).map(|c| c.ip()),
                Ok(public.into())
            );
        }
        for peer in [IpAddr::V4(public), mapped(public), v4(0, 0, 0, 0)] {
            assert_eq!(send(&open, peer, &client), Err(Denial::PeerNotAllowed));
        }
        for never in ["::", "255.255.255.255", "ff02::1", "::ffff:0.0.0.0"] {
            assert_eq!(
                send(&open, proxy_peer(), never),
                Err(Denial::ClientNotAllowed)
            );
        }
    }

    #[test]
    fn traefik_reconciles_mapped_addresses_and_strips_forwarding_metadata() {
        let ip = private_v4(0, 1);
        let mut map = traefik_headers(&ip.to_ipv6_mapped().to_string());
        map.insert(X_REAL_IP, ip.to_string().parse().expect("IP"));
        map.append("x-forwarded-port", HeaderValue::from_static("443"));
        map.append("x-forwarded-server", HeaderValue::from_static("edge"));
        map.append("x-forwarded-prefix", HeaderValue::from_static("/"));
        map.append("x-forwarded-prefix", HeaderValue::from_static("/other"));
        map.insert(header::USER_AGENT, HeaderValue::from_static("probe"));
        assert_eq!(
            traefik().admit(proxy_peer(), &Method::GET, &Uri::from_static("/"), &mut map),
            Ok(ClientAddr {
                ip: ip.into(),
                via_proxy: true,
                https: true,
            })
        );
        assert_eq!(map.len(), 2);
        assert_eq!(map[header::HOST], "engine.example.com");
        assert_eq!(map[header::USER_AGENT], "probe");
    }

    #[test]
    fn traefik_checks_all_five_headers_individually() {
        let policy = traefik();
        let request = traefik_headers("::1");
        let reject = |mut map: HeaderMap| {
            assert_eq!(
                policy.admit(proxy_peer(), &Method::GET, &Uri::from_static("/"), &mut map),
                Err(Denial::ForwardedInvalid),
                "{map:?}"
            );
        };
        for (name, bad) in [
            (
                header::HOST,
                ["engine.example.com:443", "other.example.com", ""],
            ),
            (
                X_FORWARDED_HOST,
                ["engine.example.com.", "other.example.com", ""],
            ),
            (X_FORWARDED_PROTO, ["http", "ws", "https,https"]),
            (X_REAL_IP, ["[::1]", "::1, ::1", "::1 "]),
            (FORWARDED_FOR_HEADER, ["[::1]:443", "unknown", " ::1"]),
        ] {
            let mut missing = request.clone();
            let value = missing.remove(&name).expect("present");
            reject(missing);
            let mut duplicate = request.clone();
            duplicate.append(&name, value);
            reject(duplicate);
            for invalid in bad {
                let mut map = request.clone();
                map.insert(&name, HeaderValue::from_static(invalid));
                reject(map);
            }
        }
    }

    #[test]
    fn traefik_wss_requires_a_get_websocket_handshake() {
        let mut request = traefik_headers("::1");
        request.insert(X_FORWARDED_PROTO, HeaderValue::from_static("wss"));
        let handshake = [
            (header::CONNECTION, "keep-alive, Upgrade", "notupgrade"),
            (header::UPGRADE, "WebSocket", "h2c"),
            (header::SEC_WEBSOCKET_VERSION, "13", "12"),
            (header::SEC_WEBSOCKET_KEY, "dGhlIHNhbXBsZSBub25jZQ==", "bad"),
        ];
        for (name, value, _) in &handshake {
            request.insert(name, HeaderValue::from_static(value));
        }
        let policy = traefik();
        for path in ["/rpc", "/rpc/media", "/node"] {
            let send = |method, mut map| {
                policy.admit(proxy_peer(), &method, &Uri::from_static(path), &mut map)
            };
            assert!(send(Method::GET, request.clone()).is_ok(), "{path}");
            assert_eq!(
                send(Method::POST, request.clone()),
                Err(Denial::ForwardedInvalid),
                "{path}"
            );
            for (name, _, invalid) in &handshake {
                let mut map = request.clone();
                map.insert(name, HeaderValue::from_static(invalid));
                assert_eq!(
                    send(Method::GET, map),
                    Err(Denial::ForwardedInvalid),
                    "{path}"
                );
            }
        }
    }

    #[test]
    fn traefik_only_opens_public_hooks_for_exact_https_posts() {
        let hooks = policy(&[(TRAEFIK_HOST, DOMAIN), (PUBLIC_HOOKS, "1")]).expect("hooks");
        let path = "/hooks/0123456789abcdef0123456789abcdef";
        let send = |method, target: &str, client: &str, proto| {
            let mut map = traefik_headers(client);
            map.insert(X_FORWARDED_PROTO, HeaderValue::from_static(proto));
            hooks.admit(
                proxy_peer(),
                &method,
                &target.parse().expect("URI"),
                &mut map,
            )
        };
        let public = "203.0.113.7";
        assert!(send(Method::POST, path, public, "https").is_ok());
        assert!(send(Method::GET, path, public, "https").is_err());
        assert!(send(Method::POST, &format!("{path}?"), public, "https").is_err());
        assert!(send(Method::POST, "/api/pair", public, "https").is_err());
        assert!(send(Method::POST, path, public, "http").is_err());
        assert!(send(Method::POST, path, public, "wss").is_err());
        assert!(send(Method::POST, path, "::", "https").is_err());
    }

    #[test]
    fn traefik_bypasses_only_for_bare_loopback_health_checks() {
        let policy = traefik();
        let check = |peer, method, target, mut map| {
            policy.admit(peer, &method, &Uri::from_static(target), &mut map)
        };
        let path = "/healthz";
        let local = headers(&[(&header::HOST, "localhost")]);
        assert_eq!(
            check(
                mapped(Ipv4Addr::LOCALHOST),
                Method::GET,
                path,
                local.clone()
            ),
            Ok(ClientAddr {
                ip: loopback(),
                via_proxy: false,
                https: false,
            })
        );
        assert!(check(proxy_peer(), Method::GET, path, local.clone()).is_err());
        assert!(check(loopback(), Method::HEAD, path, local.clone()).is_err());
        for other in ["/healthz?", "/healthz?x", "/healthz/", "/rpc", "/rpc/media"] {
            assert!(check(loopback(), Method::GET, other, local.clone()).is_err());
        }
        for name in [
            PROXY_KEY_HEADER,
            header::FORWARDED,
            X_REAL_IP,
            X_FORWARDED_HOST,
            X_FORWARDED_PROTO,
            FORWARDED_FOR_HEADER,
            HeaderName::from_static("x-forwarded-port"),
            HeaderName::from_static("x-forwarded-server"),
        ] {
            let mut map = local.clone();
            map.insert(&name, HeaderValue::from_static("1"));
            assert!(check(loopback(), Method::GET, path, map).is_err(), "{name}");
        }
    }

    #[test]
    fn direct_mode_never_trusts_forwarding_headers() {
        let peer = v4(192, 168, 1, 20);
        let client = private_v4(0, 1).to_string();
        for name in [&FORWARDED_FOR_HEADER, &header::FORWARDED, &X_REAL_IP] {
            assert_eq!(
                admit(&direct(), peer, &[(name, &client)]),
                Err(Denial::ForwardedUnverified),
                "{name}"
            );
        }
        assert_eq!(
            admit(&direct(), peer, &[(&PROXY_KEY_HEADER, KEY)]),
            Err(Denial::ProofNotConfigured)
        );
        assert_eq!(
            admit(&direct(), v4(203, 0, 113, 9), &[]),
            Err(Denial::PeerNotAllowed)
        );
        assert_eq!(
            admit(&direct(), mapped(Ipv4Addr::new(203, 0, 113, 9)), &[]),
            Err(Denial::PeerNotAllowed)
        );
    }

    #[test]
    fn proxy_mode_admits_only_proven_requests_or_bare_loopback() {
        let policy = proxied();
        let client = private_v4(0, 1).to_string();
        assert_eq!(
            admit(&policy, loopback(), &[]),
            Ok(ClientAddr {
                ip: loopback(),
                via_proxy: false,
                https: false,
            })
        );
        assert!(admit(&policy, IpAddr::V6(Ipv6Addr::LOCALHOST), &[]).is_ok());
        assert!(admit(&policy, mapped(Ipv4Addr::LOCALHOST), &[]).is_ok());
        assert_eq!(
            admit(&policy, proxy_peer(), &[]),
            Err(Denial::ProofRequired)
        );
        assert_eq!(
            admit(&policy, loopback(), &[(&FORWARDED_FOR_HEADER, &client)]),
            Err(Denial::ForwardedUnverified)
        );
        assert_eq!(
            admit(&policy, proxy_peer(), &[(&FORWARDED_FOR_HEADER, &client)]),
            Err(Denial::ForwardedUnverified)
        );
        let lan = Ipv4Addr::new(192, 168, 7, 8);
        assert_eq!(
            admit_forwarded(&policy, &lan.to_string()),
            Ok(ClientAddr {
                ip: IpAddr::V4(lan),
                via_proxy: true,
                https: false,
            })
        );
        let inner = private_v4(2, 3);
        assert_eq!(
            admit_forwarded(&policy, &inner.to_ipv6_mapped().to_string()),
            Ok(ClientAddr {
                ip: IpAddr::V4(inner),
                via_proxy: true,
                https: false,
            })
        );
        assert_eq!(
            admit_forwarded(&policy, &ula().to_string()),
            Ok(ClientAddr {
                ip: IpAddr::V6(ula()),
                via_proxy: true,
                https: false,
            })
        );
        // The proxy may also reach the engine over loopback.
        assert!(
            admit(
                &policy,
                loopback(),
                &[(&PROXY_KEY_HEADER, KEY), (&FORWARDED_FOR_HEADER, &client)]
            )
            .is_ok()
        );
    }

    #[test]
    fn forged_or_wrong_proofs_are_denied() {
        let policy = proxied();
        let peer = proxy_peer();
        let address = private_v4(0, 1).to_string();
        let client = (&FORWARDED_FOR_HEADER, address.as_str());
        let padded = format!("{KEY} ");
        for bad in [OTHER_KEY, &KEY[..63], "", "Bearer 0123", &padded] {
            assert_eq!(
                admit(&policy, peer, &[(&PROXY_KEY_HEADER, bad), client]),
                Err(Denial::ProofInvalid),
                "{bad}"
            );
        }
        // Even from loopback, a presented proof must be valid.
        assert_eq!(
            admit(
                &policy,
                loopback(),
                &[(&PROXY_KEY_HEADER, OTHER_KEY), client]
            ),
            Err(Denial::ProofInvalid)
        );
        // Case of the hex digits does not matter.
        let upper = KEY.to_ascii_uppercase();
        assert!(admit(&policy, peer, &[(&PROXY_KEY_HEADER, &upper), client]).is_ok());
        // A duplicate proof is denied even if one copy is valid.
        assert_eq!(
            admit(
                &policy,
                peer,
                &[(&PROXY_KEY_HEADER, KEY), (&PROXY_KEY_HEADER, KEY), client]
            ),
            Err(Denial::ProofInvalid)
        );
        assert_eq!(
            admit(
                &policy,
                peer,
                &[
                    (&PROXY_KEY_HEADER, OTHER_KEY),
                    (&PROXY_KEY_HEADER, KEY),
                    client
                ]
            ),
            Err(Denial::ProofInvalid)
        );
        // Forwarded and X-Real-IP are denied even with a valid proof.
        let forwarded = format!("for={address}");
        for name in [&header::FORWARDED, &X_REAL_IP] {
            assert_eq!(
                admit(
                    &policy,
                    peer,
                    &[(&PROXY_KEY_HEADER, KEY), client, (name, &forwarded)]
                ),
                Err(Denial::ForwardedUnverified),
                "{name}"
            );
        }
    }

    #[test]
    fn forwarded_for_must_be_one_bare_address() {
        let policy = proxied();
        let a = private_v4(0, 1);
        let b = private_v4(0, 2);
        let [o1, o2, o3, o4] = a.octets();
        let link_local = Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 1);
        let cases = [
            format!("{a}, {b}"),
            format!("{a},{b}"),
            format!("{a} {b}"),
            format!("{a}:443"),
            format!("[{}]", ula()),
            format!("[{}]:443", ula()),
            format!("{link_local}%eth0"),
            format!("0{o1}.{o2}.{o3}.{o4}"),
            format!("{o1}.{o2}.{o3}"),
            format!("for={a}"),
            "unknown".to_owned(),
            "localhost".to_owned(),
            String::new(),
        ];
        for bad in &cases {
            assert_eq!(
                admit_forwarded(&policy, bad),
                Err(Denial::ForwardedInvalid),
                "{bad}"
            );
        }
        let peer = proxy_peer();
        assert_eq!(
            admit(&policy, peer, &[(&PROXY_KEY_HEADER, KEY)]),
            Err(Denial::ForwardedInvalid)
        );
        let a = a.to_string();
        assert_eq!(
            admit(
                &policy,
                peer,
                &[
                    (&PROXY_KEY_HEADER, KEY),
                    (&FORWARDED_FOR_HEADER, &a),
                    (&FORWARDED_FOR_HEADER, &a),
                ]
            ),
            Err(Denial::ForwardedInvalid)
        );
    }

    #[test]
    fn public_clients_and_proxies_need_allow_public() {
        let public_client = "203.0.113.7";
        for client in [public_client, "::ffff:203.0.113.7", "2001:db8::7"] {
            assert_eq!(
                admit_forwarded(&proxied(), client),
                Err(Denial::ClientNotAllowed),
                "{client}"
            );
        }
        assert_eq!(
            admit_forwarded(&public_proxied(), public_client),
            Ok(ClientAddr {
                ip: v4(203, 0, 113, 7),
                via_proxy: true,
                https: false,
            })
        );
        for never in [
            "0.0.0.0",
            "::",
            "255.255.255.255",
            "224.0.0.1",
            "ff02::1",
            "::ffff:0.0.0.0",
        ] {
            assert_eq!(
                admit_forwarded(&public_proxied(), never),
                Err(Denial::ClientNotAllowed),
                "{never}"
            );
        }
        let client = private_v4(0, 1).to_string();
        let pairs = [(&PROXY_KEY_HEADER, KEY), (&FORWARDED_FOR_HEADER, &*client)];
        let public_proxy = v4(198, 51, 100, 4);
        assert_eq!(
            admit(&proxied(), public_proxy, &pairs),
            Err(Denial::PeerNotAllowed)
        );
        assert!(admit(&public_proxied(), public_proxy, &pairs).is_ok());
        // Allowing public addresses does not relax the proof requirement.
        assert_eq!(
            admit(&public_proxied(), public_proxy, &[]),
            Err(Denial::ProofRequired)
        );
    }

    #[test]
    fn admitted_requests_lose_proof_and_forwarding_headers() {
        let client = private_v4(0, 1).to_string();
        let mut map = headers(&[
            (&PROXY_KEY_HEADER, KEY),
            (&FORWARDED_FOR_HEADER, &client),
            (&X_FORWARDED_HOST, "engine.example.com"),
            (&X_FORWARDED_PROTO, "https"),
            (&header::USER_AGENT, "probe"),
        ]);
        let (method, uri) = (Method::GET, Uri::from_static("/"));
        proxied()
            .admit(proxy_peer(), &method, &uri, &mut map)
            .expect("admitted");
        assert_eq!(map.len(), 1, "{map:?}");
        assert!(map.contains_key(header::USER_AGENT));

        let mut map = headers(&[(&X_FORWARDED_PROTO, "https")]);
        let client = direct()
            .admit(loopback(), &method, &uri, &mut map)
            .expect("admitted");
        assert!(map.is_empty(), "{map:?}");
        assert!(!client.https(), "direct mode never trusts the scheme");
    }

    #[test]
    fn forwarded_scheme_is_trusted_only_with_a_valid_proof() {
        let client = private_v4(0, 1).to_string();
        let (proof, forwarded_for, proto_header) =
            (PROXY_KEY_HEADER, FORWARDED_FOR_HEADER, X_FORWARDED_PROTO);
        let proven = |proto: &[&str]| {
            let mut pairs = vec![(&proof, KEY), (&forwarded_for, client.as_str())];
            pairs.extend(proto.iter().map(|value| (&proto_header, *value)));
            admit(&proxied(), proxy_peer(), &pairs)
        };
        assert_eq!(proven(&[]).map(|c| c.https()), Ok(false));
        assert_eq!(proven(&["http"]).map(|c| c.https()), Ok(false));
        assert_eq!(proven(&["https"]).map(|c| c.https()), Ok(true));
        for bad in [
            &["HTTPS"][..],
            &["ws"][..],
            &["https, http"][..],
            &["https", "https"][..],
        ] {
            assert_eq!(proven(bad), Err(Denial::ForwardedInvalid), "{bad:?}");
        }
        let spoofed = admit(&proxied(), loopback(), &[(&X_FORWARDED_PROTO, "https")]);
        assert_eq!(spoofed.map(|c| c.https()), Ok(false));
    }
}
