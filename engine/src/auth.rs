//! Pairing and device authentication.
//!
//! The operator issues a one-time pairing token for a device or a node.
//! Redeeming it, once, before it expires, and only as the kind it was
//! issued for, creates a device row of that kind and returns that device's
//! key. Later requests present the key. Tokens and keys are 32 CSPRNG
//! bytes written as 64 lowercase hex characters; the database holds only
//! their SHA-256 digests, so a database leak does not reveal usable
//! credentials. Every check reads the database, so a revocation takes
//! effect on the next check.
//!
//! Redemption attempts are rate limited per source address in fixed
//! windows stored in the database, so the limit holds across requests and
//! engine instances. Devices in the app may also mint node tokens, never
//! device tokens; at most [`MAX_NODE_INVITES`] of those can be unexpired
//! at once. Nothing here logs.

use std::fmt;
use std::net::IpAddr;
use std::str::FromStr;

use serde::Deserialize;
use sha2::{Digest, Sha256};
use sqlx::PgPool;

use crate::Fault;

const SECRET_BYTES: usize = 32;
/// Redemption attempts allowed per source in one window.
const PAIR_PER_SOURCE: i64 = 10;
/// Redemption attempts allowed from all sources together in one window.
/// Also bounds the rows in `croffle.pair_attempts`.
const PAIR_GLOBAL: i64 = 100;
/// Advisory lock that serializes the limiter across engine instances.
const LIMITER_LOCK: i64 = 0x6372_6f66_7061_6972;
/// Unexpired node pairing tokens allowed at once before a device in the
/// app may mint another one.
pub const MAX_NODE_INVITES: i64 = 5;
/// Advisory lock that serializes node invites across engine instances.
const INVITE_LOCK: i64 = 0x6372_6f66_696e_7674;

/// What a credential may act as. Deserializes only from `"device"` or
/// `"node"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Device,
    Node,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Device => "device",
            Self::Node => "node",
        }
    }

    fn from_node(node: bool) -> Self {
        if node { Self::Node } else { Self::Device }
    }
}

impl FromStr for Kind {
    type Err = Fault;

    fn from_str(text: &str) -> Result<Self, Fault> {
        match text {
            "device" => Ok(Self::Device),
            "node" => Ok(Self::Node),
            _ => Err(Fault::Invalid),
        }
    }
}

/// An active, authenticated device or node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Principal {
    pub id: i64,
    pub kind: Kind,
}

/// The result of a pairing: the new device and its key. The key is shown
/// only here; `Debug` leaves it out.
#[derive(Clone)]
pub struct Credentials {
    pub id: i64,
    pub key: String,
    pub kind: Kind,
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credentials")
            .field("id", &self.id)
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

/// A paired device or node as listed, without key material.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceInfo {
    pub id: i64,
    pub kind: Kind,
    pub revoked: bool,
}

#[derive(Clone)]
pub struct Auth {
    pool: PgPool,
}

impl Auth {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Creates a single-use pairing token for `kind`, valid for five
    /// minutes. Expired tokens are pruned at the same time.
    pub async fn issue(&self, kind: Kind) -> Result<String, Fault> {
        let token = secret()?;
        sqlx::query(
            "WITH pruned AS (DELETE FROM croffle.pairing_tokens WHERE expires_at <= now()) \
             INSERT INTO croffle.pairing_tokens (hash, kind, expires_at) \
             VALUES ($1, $2, now() + interval '5 minutes')",
        )
        .bind(digest(&token).as_slice())
        .bind(kind.as_str())
        .execute(&self.pool)
        .await?;
        Ok(hex::encode(token))
    }

    /// Creates a single-use node pairing token for a device in the app,
    /// valid for five minutes, or refuses with `Limited` while
    /// [`MAX_NODE_INVITES`] node tokens (from the app or the operator) are
    /// still unexpired. Expired tokens are pruned first.
    pub async fn invite_node(&self) -> Result<String, Fault> {
        let token = secret()?;
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(INVITE_LOCK)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM croffle.pairing_tokens WHERE expires_at <= now()")
            .execute(&mut *tx)
            .await?;
        let outstanding: i64 =
            sqlx::query_scalar("SELECT count(*) FROM croffle.pairing_tokens WHERE kind = 'node'")
                .fetch_one(&mut *tx)
                .await?;
        if outstanding >= MAX_NODE_INVITES {
            return Err(Fault::Limited);
        }
        sqlx::query(
            "INSERT INTO croffle.pairing_tokens (hash, kind, expires_at) \
             VALUES ($1, 'node', now() + interval '5 minutes')",
        )
        .bind(digest(&token).as_slice())
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(hex::encode(token))
    }

    /// Consumes a pairing token for `kind` from `ip` and creates a device
    /// of that kind. A token of another kind is `Unauthorized`, like an
    /// unknown one, and stays unused. Every attempt counts against the
    /// limiter before the token is looked at; a limited attempt leaves the
    /// token unused.
    pub async fn redeem(&self, token: &str, kind: Kind, ip: IpAddr) -> Result<Credentials, Fault> {
        self.admit(ip).await?;
        let hash = decode(token).ok_or(Fault::Unauthorized)?;
        let key = secret()?;
        // Deleting the token and inserting the device in one statement
        // makes the redemption atomic: of concurrent attempts, only the
        // one whose DELETE removes the row inserts a device.
        let id: i64 = sqlx::query_scalar(
            "WITH token AS ( \
                 DELETE FROM croffle.pairing_tokens \
                 WHERE hash = $1 AND kind = $2 AND expires_at > now() RETURNING kind) \
             INSERT INTO croffle.devices (kind, key_hash) \
             SELECT kind, $3 FROM token \
             RETURNING id",
        )
        .bind(hash.as_slice())
        .bind(kind.as_str())
        .bind(digest(&key).as_slice())
        .fetch_optional(&self.pool)
        .await?
        .ok_or(Fault::Unauthorized)?;
        Ok(Credentials {
            id,
            key: hex::encode(key),
            kind,
        })
    }

    /// Authenticates a device key. Unknown, malformed, and revoked keys
    /// are all `Unauthorized`.
    pub async fn verify(&self, key: &str) -> Result<Principal, Fault> {
        let hash = decode(key).ok_or(Fault::Unauthorized)?;
        let (id, node): (i64, bool) = sqlx::query_as(
            "SELECT id, kind = 'node' FROM croffle.devices \
             WHERE key_hash = $1 AND revoked_at IS NULL",
        )
        .bind(hash.as_slice())
        .fetch_optional(&self.pool)
        .await?
        .ok_or(Fault::Unauthorized)?;
        Ok(Principal {
            id,
            kind: Kind::from_node(node),
        })
    }

    /// Confirms that `device_id` is still active and of `kind`: unknown or
    /// revoked is `Unauthorized`, another kind is `Forbidden`.
    pub async fn check(&self, device_id: i64, kind: Kind) -> Result<(), Fault> {
        let node: bool = sqlx::query_scalar(
            "SELECT kind = 'node' FROM croffle.devices WHERE id = $1 AND revoked_at IS NULL",
        )
        .bind(device_id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or(Fault::Unauthorized)?;
        if Kind::from_node(node) == kind {
            Ok(())
        } else {
            Err(Fault::Forbidden)
        }
    }

    /// Revokes a device or node for good, by the operator or from the app
    /// by an authenticated device, and answers it. Repeating it is a no-op;
    /// an unknown ID is `Invalid`.
    pub async fn revoke(&self, device_id: i64) -> Result<DeviceInfo, Fault> {
        let (id, node): (i64, bool) = sqlx::query_as(
            "UPDATE croffle.devices SET revoked_at = coalesce(revoked_at, now()) \
             WHERE id = $1 RETURNING id, kind = 'node'",
        )
        .bind(device_id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or(Fault::Invalid)?;
        Ok(DeviceInfo {
            id,
            kind: Kind::from_node(node),
            revoked: true,
        })
    }

    /// Every paired device and node, oldest first, for the operator and
    /// for authenticated devices in the app.
    pub async fn devices(&self) -> Result<Vec<DeviceInfo>, Fault> {
        let rows: Vec<(i64, bool, bool)> = sqlx::query_as(
            "SELECT id, kind = 'node', revoked_at IS NOT NULL FROM croffle.devices ORDER BY id",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(id, node, revoked)| DeviceInfo {
                id,
                kind: Kind::from_node(node),
                revoked,
            })
            .collect())
    }

    /// Counts one redemption attempt from `ip`, or refuses it with
    /// `Limited` when the source or the engine as a whole used up the
    /// current window. Refused attempts are not counted.
    async fn admit(&self, ip: IpAddr) -> Result<(), Fault> {
        let source = source(ip);
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(LIMITER_LOCK)
            .execute(&mut *tx)
            .await?;
        // Windows are one minute long on the database clock, shared by
        // every instance; rows of older windows are dropped.
        sqlx::query(
            "DELETE FROM croffle.pair_attempts \
             WHERE window_start <> date_bin('1 minute', now(), timestamptz 'epoch')",
        )
        .execute(&mut *tx)
        .await?;
        let (mine, total): (i64, i64) = sqlx::query_as(
            "SELECT coalesce(sum(attempts) FILTER (WHERE source = $1), 0), \
                    coalesce(sum(attempts), 0) \
             FROM croffle.pair_attempts",
        )
        .bind(source.as_slice())
        .fetch_one(&mut *tx)
        .await?;
        if mine >= PAIR_PER_SOURCE || total >= PAIR_GLOBAL {
            return Err(Fault::Limited);
        }
        sqlx::query(
            "INSERT INTO croffle.pair_attempts AS a (source, window_start, attempts) \
             VALUES ($1, date_bin('1 minute', now(), timestamptz 'epoch'), 1) \
             ON CONFLICT (source) DO UPDATE SET attempts = a.attempts + 1",
        )
        .bind(source.as_slice())
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }
}

fn secret() -> Result<[u8; SECRET_BYTES], Fault> {
    let mut bytes = [0; SECRET_BYTES];
    getrandom::fill(&mut bytes).map_err(|_| Fault::Unavailable)?;
    Ok(bytes)
}

fn digest(secret: &[u8]) -> [u8; 32] {
    Sha256::digest(secret).into()
}

/// Digest of a token or key in its only accepted form: exactly 64
/// lowercase hex characters.
fn decode(text: &str) -> Option<[u8; 32]> {
    if text.len() != SECRET_BYTES * 2
        || !text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return None;
    }
    let mut bytes = [0; SECRET_BYTES];
    hex::decode_to_slice(text, &mut bytes).ok()?;
    Some(digest(&bytes))
}

/// Limiter key: the IPv4 address (also when IPv4-mapped), or the IPv6 /64
/// network, since one IPv6 host usually controls a whole /64.
fn source(ip: IpAddr) -> [u8; 16] {
    match ip.to_canonical() {
        IpAddr::V4(v4) => v4.to_ipv6_mapped().octets(),
        IpAddr::V6(v6) => {
            let mut octets = v6.octets();
            octets[8..].fill(0);
            octets
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, Ipv6Addr};

    use super::*;

    #[test]
    fn decodes_only_canonical_secrets() {
        let text = "0123456789abcdef".repeat(4);
        assert!(decode(&text).is_some());
        assert_eq!(decode(&text), decode(&text));
        for bad in [
            String::new(),
            text.to_uppercase(),
            text[..63].to_owned(),
            format!("{text}0"),
            format!(" {}", &text[1..]),
            format!("{}g", &text[..63]),
        ] {
            assert_eq!(decode(&bad), None, "{bad:?}");
        }
    }

    #[test]
    fn keys_sources_by_address_or_ipv6_prefix() {
        let v4 = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 7));
        let mapped = IpAddr::V6(Ipv4Addr::new(192, 168, 1, 7).to_ipv6_mapped());
        assert_eq!(source(v4), source(mapped));
        assert_ne!(
            source(v4),
            source(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 8)))
        );

        let host = |last| IpAddr::V6(Ipv6Addr::new(0xfd00, 0, 0, 1, 0, 0, 0, last));
        assert_eq!(source(host(1)), source(host(2)));
        let other = IpAddr::V6(Ipv6Addr::new(0xfd00, 0, 0, 2, 0, 0, 0, 1));
        assert_ne!(source(host(1)), source(other));
    }

    #[test]
    fn parses_kinds_strictly() {
        for kind in [Kind::Device, Kind::Node] {
            assert_eq!(kind.as_str().parse(), Ok(kind));
        }
        assert_eq!("Device".parse::<Kind>(), Err(Fault::Invalid));
    }
}
