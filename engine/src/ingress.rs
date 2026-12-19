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
//! - **Direct mode** (no `CROFFLE_PROXY_KEY`): the TCP peer is the client.
//!   Forwarding headers are never trusted; a request carrying one is denied.
//! - **Trusted proxy mode** (`CROFFLE_PROXY_KEY` set): a request from the
//!   proxy proves itself with exactly one `X-Croffle-Proxy-Key` header equal
//!   to the key and names the client in exactly one `X-Forwarded-For` header
//!   holding one bare IP address. Both the proxy (TCP peer) and the client
//!   must pass the address policy. Without the proof only a loopback peer
//!   without forwarding headers is admitted, so the local health check keeps
//!   working and nothing else bypasses the proxy.
//!
//! `Forwarded` and `X-Real-IP` are always denied. Every denial looks the
//! same to the client. Admitted requests carry a [`ClientAddr`] extension and
//! no longer contain the proof or forwarding headers, so handlers and logs
//! cannot see the key or trust a forwarded value by accident.

use std::ffi::OsString;
use std::fmt;
use std::net::IpAddr;

use axum::http::HeaderMap;
use axum::http::header::{self, HeaderName, HeaderValue};
use subtle::ConstantTimeEq;

use crate::config::{ConfigError, read_var};

/// Variable that allows public client and peer addresses when set to `1`.
pub const ALLOW_PUBLIC: &str = "CROFFLE_ALLOW_PUBLIC";
/// Variable holding the shared proxy key: 64 hexadecimal characters.
pub const PROXY_KEY: &str = "CROFFLE_PROXY_KEY";
/// Header in which the trusted proxy presents [`PROXY_KEY`].
pub const PROXY_KEY_HEADER: HeaderName = HeaderName::from_static("x-croffle-proxy-key");
/// Header in which the trusted proxy names the client address.
pub const FORWARDED_FOR_HEADER: HeaderName = HeaderName::from_static("x-forwarded-for");

const ALLOW_PUBLIC_MAX_LEN: usize = 8;
const PROXY_KEY_BYTES: usize = 32;
const PROXY_KEY_HEX_LEN: usize = PROXY_KEY_BYTES * 2;
const X_REAL_IP: HeaderName = HeaderName::from_static("x-real-ip");
const X_FORWARDED_HOST: HeaderName = HeaderName::from_static("x-forwarded-host");
const X_FORWARDED_PROTO: HeaderName = HeaderName::from_static("x-forwarded-proto");

/// Validated admission policy.
#[derive(Clone, Default)]
pub struct IngressPolicy {
    allow_public: bool,
    proxy_key: Option<ProxyKey>,
}

impl IngressPolicy {
    /// Reads [`ALLOW_PUBLIC`] and [`PROXY_KEY`] through `lookup`. Unset
    /// variables mean private addresses only and direct mode.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<OsString>) -> Result<Self, ConfigError> {
        let allow_public = match read_var(&lookup, ALLOW_PUBLIC, ALLOW_PUBLIC_MAX_LEN)?.as_deref() {
            None | Some("0") => false,
            Some("1") => true,
            Some(_) => {
                return Err(ConfigError::Invalid {
                    name: ALLOW_PUBLIC,
                    reason: "expected 0 or 1",
                });
            }
        };
        let proxy_key = read_var(&lookup, PROXY_KEY, PROXY_KEY_HEX_LEN)?
            .map(|raw| {
                ProxyKey::from_hex(raw.as_bytes()).ok_or(ConfigError::Invalid {
                    name: PROXY_KEY,
                    reason: "expected exactly 64 hexadecimal characters",
                })
            })
            .transpose()?;
        Ok(Self {
            allow_public,
            proxy_key,
        })
    }

    /// Whether public addresses are allowed.
    pub fn allow_public(&self) -> bool {
        self.allow_public
    }

    /// Whether trusted proxy mode is configured.
    pub fn trusts_proxy(&self) -> bool {
        self.proxy_key.is_some()
    }

    /// Decides whether a request from TCP peer `peer` with `headers` is
    /// admitted. On success the proof and forwarding headers are removed
    /// from `headers` and the client the request acts for is returned.
    pub fn admit(&self, peer: IpAddr, headers: &mut HeaderMap) -> Result<ClientAddr, Denial> {
        let peer = peer.to_canonical();
        if !self.allows(peer) {
            return Err(Denial::PeerNotAllowed);
        }
        if headers.contains_key(header::FORWARDED) || headers.contains_key(X_REAL_IP) {
            return Err(Denial::ForwardedUnverified);
        }
        let proof = single(headers, &PROXY_KEY_HEADER).map_err(|()| Denial::ProofInvalid)?;
        let client = match (&self.proxy_key, proof) {
            (_, None) => {
                if headers.contains_key(FORWARDED_FOR_HEADER) {
                    return Err(Denial::ForwardedUnverified);
                }
                if self.proxy_key.is_some() && !peer.is_loopback() {
                    return Err(Denial::ProofRequired);
                }
                ClientAddr {
                    ip: peer,
                    via_proxy: false,
                    https: false,
                }
            }
            (None, Some(_)) => return Err(Denial::ProofNotConfigured),
            (Some(key), Some(proof)) => {
                if !key.matches(proof.as_bytes()) {
                    return Err(Denial::ProofInvalid);
                }
                let ip = single(headers, &FORWARDED_FOR_HEADER)
                    .ok()
                    .flatten()
                    .and_then(parse_ip)
                    .ok_or(Denial::ForwardedInvalid)?
                    .to_canonical();
                if !self.allows(ip) {
                    return Err(Denial::ClientNotAllowed);
                }
                let https = match single(headers, &X_FORWARDED_PROTO) {
                    Ok(None) => false,
                    Ok(Some(value)) if value == "http" => false,
                    Ok(Some(value)) if value == "https" => true,
                    _ => return Err(Denial::ForwardedInvalid),
                };
                ClientAddr {
                    ip,
                    via_proxy: true,
                    https,
                }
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

    /// Address policy for an already canonical address.
    fn allows(&self, ip: IpAddr) -> bool {
        let never = match ip {
            IpAddr::V4(v4) => v4.is_unspecified() || v4.is_multicast() || v4.is_broadcast(),
            IpAddr::V6(v6) => v6.is_unspecified() || v6.is_multicast(),
        };
        !never && (self.allow_public || is_private(ip))
    }
}

impl fmt::Debug for IngressPolicy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IngressPolicy")
            .field("allow_public", &self.allow_public)
            .field("proxy_key", &self.proxy_key.as_ref().map(|_| "<redacted>"))
            .finish()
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

/// One bare IP address: no list, port, brackets, zone, or whitespace.
fn parse_ip(value: &HeaderValue) -> Option<IpAddr> {
    value.to_str().ok()?.parse().ok()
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
    /// Client address: the forwarded address in trusted proxy mode,
    /// otherwise the TCP peer. IPv4-mapped IPv6 is reported as IPv4.
    pub fn ip(&self) -> IpAddr {
        self.ip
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
    /// A forwarding header without a valid proof, or `Forwarded`/`X-Real-IP`.
    ForwardedUnverified,
    /// A valid proof with a missing, duplicate, or malformed `X-Forwarded-For`.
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
        policy.admit(peer, &mut headers(pairs))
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
                max_len: ALLOW_PUBLIC_MAX_LEN
            })
        );
        assert_eq!(
            policy(&[(ALLOW_PUBLIC, "")]).map(|_| ()),
            Err(ConfigError::Empty { name: ALLOW_PUBLIC })
        );

        assert!(proxied().trusts_proxy());
        assert!(policy(&[(PROXY_KEY, &KEY.to_ascii_uppercase())]).is_ok());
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
        proxied().admit(proxy_peer(), &mut map).expect("admitted");
        assert_eq!(map.len(), 1, "{map:?}");
        assert!(map.contains_key(header::USER_AGENT));

        let mut map = headers(&[(&X_FORWARDED_PROTO, "https")]);
        let client = direct().admit(loopback(), &mut map).expect("admitted");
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
