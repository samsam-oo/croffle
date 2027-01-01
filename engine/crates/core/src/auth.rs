//! Pairing and device authentication.
//!
//! Operator and node tokens are single-use. A device may also issue
//! reusable sign-in links. Each distinct successful claim, only as the
//! kind issued, creates a device row of that kind and returns that device's
//! key. Later requests present the key. Tokens and keys are 64 lowercase
//! hex characters: 32 random bytes in the original workspace; in other
//! workspaces an eight-byte route followed by 24 random bytes. Only the
//! route and SHA-256 digests are stored, so a database leak does not reveal usable
//! credentials. Every check reads the database, so a revocation takes
//! effect on the next check.
//!
//! Redemption attempts are rate limited per source address in fixed
//! windows stored in the database, so the limit holds across requests and
//! engine instances. Devices in the app may also mint node tokens;
//! at most [`MAX_NODE_INVITES`] of those can be unexpired
//! at once. Nothing here logs.
//!
//! A device may have one linked node, the node of its own computer. Only an
//! invite the device itself asked for ([`Auth::invite_linked_node`]) makes
//! that link; an ordinary node never gets one. It gives no rights. A device
//! holds at most one such invite, and none while it has a linked node, so
//! no older invite can bring a removed node back. Revoking the device
//! revokes its linked node too, not the other way round.
//!
//! For the device list, each row keeps only the latest client address and
//! coarse [`Client`] description, set by pairing and replaced by every
//! authenticated connection, plus the time of that connection and, for a
//! node, the host name it reported then. A node's `name` is the user's
//! (see [`crate::nodes`]); nothing here changes it. Revoking
//! deletes the row; only its numeric ID stays, in `croffle.actors`, for
//! history.

use std::fmt;
use std::net::IpAddr;
use std::str::FromStr;

use crate::db::PgPool;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Transaction};

use crate::Fault;
use crate::accounts::{Accounts, ROUTE_BYTES};
use crate::events;
use crate::user_agent::Client;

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

/// Where a pairing or connection came from: the admitted client address
/// and, when recognized, the coarse client. A bare address converts into
/// one without a client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Contact {
    pub ip: IpAddr,
    pub client: Option<Client>,
}

impl From<IpAddr> for Contact {
    fn from(ip: IpAddr) -> Self {
        Self { ip, client: None }
    }
}

/// An active device or node as listed, without key material. Times are
/// Unix milliseconds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    pub id: i64,
    pub kind: Kind,
    pub paired_at: i64,
    /// Address of the last authenticated connection, or of the pairing
    /// before the first one; `None` for rows paired before it was kept.
    pub last_ip: Option<IpAddr>,
    /// [`Client`] label of the same request; always `None` for nodes.
    pub client: Option<String>,
    /// Last authenticated `/ws` (device) or `/node` (node) connection.
    pub last_connected_at: Option<i64>,
    /// Name the user gave a node; always `None` for devices.
    pub name: Option<String>,
    /// Host name a node reported on its last connection; always `None` for
    /// devices.
    pub hostname: Option<String>,
    /// The device a linked node belongs to; `None` for every other node and
    /// for devices.
    pub linked_device_id: Option<i64>,
}

type ListedRow = (
    i64,
    bool,
    i64,
    Option<String>,
    Option<String>,
    Option<i64>,
    Option<String>,
    Option<String>,
    Option<i64>,
);

impl From<ListedRow> for DeviceInfo {
    fn from(
        (
            id,
            node,
            paired_at,
            last_ip,
            client,
            last_connected_at,
            name,
            hostname,
            linked_device_id,
        ): ListedRow,
    ) -> Self {
        Self {
            id,
            kind: Kind::from_node(node),
            paired_at,
            // The column only holds host addresses, which always parse.
            last_ip: last_ip.and_then(|ip| ip.parse().ok()),
            client,
            last_connected_at,
            name,
            hostname,
            linked_device_id,
        }
    }
}

/// Share-locks `devices` until commit; `Unauthorized` unless every one is
/// an active device.
pub async fn lock_devices(
    tx: &mut Transaction<'_, Postgres>,
    devices: &[i64],
) -> Result<(), Fault> {
    let active: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM croffle.devices WHERE id = ANY($1) AND kind = 'device' FOR SHARE",
    )
    .bind(devices)
    .fetch_all(&mut **tx)
    .await?;
    if devices.iter().all(|device| active.contains(device)) {
        Ok(())
    } else {
        Err(Fault::Unauthorized)
    }
}

#[derive(Clone)]
pub struct Auth {
    pool: PgPool,
    accounts: Option<Accounts>,
}

impl Auth {
    /// Standalone operation on a database, for example the operator CLI.
    pub fn new(pool: PgPool) -> Self {
        Self {
            accounts: crate::accounts::for_pool(&pool),
            pool,
        }
    }

    pub(crate) fn for_account(pool: PgPool, accounts: Accounts) -> Self {
        Self {
            pool,
            accounts: Some(accounts),
        }
    }

    /// Always read suspension from the control database, not from a copy of
    /// the directory schema that happens to exist in a member workspace.
    pub async fn active(&self) -> Result<(), Fault> {
        let active: bool = match &self.accounts {
            None if crate::accounts::member_id(&self.pool).is_some() => {
                return Err(Fault::Unavailable);
            }
            Some(accounts) if !accounts.is_primary() => {
                sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM croffle.users \
                     WHERE id = $1 AND provisioned AND NOT suspended)",
                )
                .bind(accounts.id().await?)
                .fetch_one(accounts.control())
                .await?
            }
            _ => {
                sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM croffle.users \
                     WHERE is_primary AND provisioned AND NOT suspended)",
                )
                .fetch_one(&self.pool)
                .await?
            }
        };
        if active {
            Ok(())
        } else {
            Err(Fault::Forbidden)
        }
    }

    /// Random value bound to this workspace for delivery through the one
    /// public listener. Non-routed secrets continue to use `secret()`.
    pub async fn credential(&self) -> Result<[u8; SECRET_BYTES], Fault> {
        let mut bytes = secret()?;
        if let Some(accounts) = &self.accounts
            && !accounts.is_primary()
        {
            let route: Vec<u8> = sqlx::query_scalar(
                "SELECT route FROM croffle.users WHERE id = $1 AND provisioned AND NOT suspended",
            )
            .bind(accounts.id().await?)
            .fetch_optional(accounts.control())
            .await?
            .ok_or(Fault::Forbidden)?;
            bytes[..ROUTE_BYTES].copy_from_slice(&route);
        } else {
            self.active().await?;
        }
        Ok(bytes)
    }

    /// Operator only. Replace the outstanding first-owner link, or return
    /// `None` if setup was already complete when the command began. Never
    /// put these secrets in `pairing_tokens`: they require a profile.
    pub async fn issue_owner_setup(&self) -> Result<Option<String>, Fault> {
        let pending: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM croffle.owner_setup)")
            .fetch_one(&self.pool)
            .await?;
        if !pending {
            return Ok(None);
        }
        // If a device paired since the check, fail instead of handing out
        // an ordinary link to a now occupied workspace.
        let token = secret()?;
        sqlx::query(
            "UPDATE croffle.owner_setup SET hash = $1, \
             expires_at = clock_timestamp() + interval '5 minutes' RETURNING singleton",
        )
        .bind(digest(&token).as_slice())
        .fetch_optional(&self.pool)
        .await?
        .ok_or(Fault::Conflict)?;
        Ok(Some(hex::encode(token)))
    }

    /// Creates a single-use pairing token for `kind`, valid for five
    /// minutes. Expired tokens are pruned at the same time.
    pub async fn issue(&self, kind: Kind) -> Result<String, Fault> {
        let token = self.credential().await?;
        let mut tx = self.issuance().await?;
        sqlx::query(
            "WITH pruned AS (DELETE FROM croffle.pairing_tokens WHERE expires_at <= now()) \
             INSERT INTO croffle.pairing_tokens (hash, kind, created_at, expires_at) \
             VALUES ($1, $2, now(), now() + interval '5 minutes')",
        )
        .bind(digest(&token).as_slice())
        .bind(kind.as_str())
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(hex::encode(token))
    }

    // Serialize with suspension even if it races the credential lookup.
    // Only the trusted pool binding can select a member workspace.
    async fn issuance(&self) -> Result<Transaction<'static, Postgres>, Fault> {
        let mut tx = self.pool.begin().await?;
        let member = self.pool.member_id();
        if member.is_some() {
            sqlx::query("SET LOCAL croffle.workspace = 'primary'")
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query(
            "SELECT FROM croffle.users WHERE provisioned AND NOT suspended AND \
             (id = $1 OR ($1 IS NULL AND is_primary)) FOR SHARE",
        )
        .bind(member)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Fault::Forbidden)?;
        if let Some(id) = member {
            sqlx::query("SELECT set_config('croffle.workspace', $1, true)")
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        Ok(tx)
    }

    /// Creates a single-use node pairing token for a device in the app,
    /// valid for five minutes, or refuses with `Limited` while
    /// [`MAX_NODE_INVITES`] node tokens (from the app or the operator) are
    /// still unexpired. Expired tokens are pruned first.
    pub async fn invite_node(&self, device: i64) -> Result<String, Fault> {
        let token = self.credential().await?;
        let mut tx = self.issuance().await?;
        lock_devices(&mut tx, &[device]).await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(INVITE_LOCK)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "DELETE FROM croffle.pairing_tokens WHERE kind = 'node' AND expires_at <= now()",
        )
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
            "INSERT INTO croffle.pairing_tokens (hash, kind, issued_by_device, created_at, expires_at) \
             VALUES ($1, 'node', $2, now(), now() + interval '5 minutes')",
        )
        .bind(digest(&token).as_slice())
        .bind(device)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(hex::encode(token))
    }

    /// The linked node of the active device `device`, if it has one;
    /// `Unauthorized` when the device is not active.
    pub async fn linked_node(&self, device: i64) -> Result<Option<i64>, Fault> {
        sqlx::query_scalar(
            "SELECT n.id FROM croffle.devices d \
             LEFT JOIN croffle.devices n ON n.linked_device_id = d.id \
             WHERE d.id = $1 AND d.kind = 'device'",
        )
        .bind(device)
        .fetch_optional(&self.pool)
        .await?
        .ok_or(Fault::Unauthorized)
    }

    /// Creates a single-use token, valid for five minutes, that pairs the
    /// linked node of `device`. It replaces the device's earlier one, which
    /// no longer pairs. `Conflict` while the device has a linked node,
    /// `Unauthorized` when it is not active, `Forbidden` for a node. These
    /// tokens do not count towards [`MAX_NODE_INVITES`].
    pub async fn invite_linked_node(&self, device: i64) -> Result<String, Fault> {
        let token = self.credential().await?;
        let mut tx = self.issuance().await?;
        // The lock on the device puts its invites, redemptions, and
        // revocation in one order.
        let node: bool = sqlx::query_scalar(
            "SELECT kind = 'node' FROM croffle.devices WHERE id = $1 FOR NO KEY UPDATE",
        )
        .bind(device)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Fault::Unauthorized)?;
        if node {
            return Err(Fault::Forbidden);
        }
        let linked: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM croffle.devices WHERE linked_device_id = $1)",
        )
        .bind(device)
        .fetch_one(&mut *tx)
        .await?;
        if linked {
            return Err(Fault::Conflict);
        }
        sqlx::query(
            "INSERT INTO croffle.linked_node_invites (device_id, hash, expires_at) \
             VALUES ($1, $2, now() + interval '5 minutes') \
             ON CONFLICT (workspace_id, device_id) DO UPDATE \
             SET hash = EXCLUDED.hash, expires_at = EXCLUDED.expires_at",
        )
        .bind(device)
        .bind(digest(&token).as_slice())
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(hex::encode(token))
    }

    /// Consumes a pairing token for `kind` from `from` and creates a
    /// device of that kind, recording its address and, for a device, its
    /// client. A node token from [`Auth::invite_linked_node`] also links the
    /// node to the device that asked for it. A token of another kind is
    /// `Unauthorized`, like an unknown one, and stays unused. Every attempt
    /// counts against the limiter before the token is looked at; a limited
    /// attempt leaves the token unused.
    pub async fn redeem(
        &self,
        token: &str,
        kind: Kind,
        from: impl Into<Contact>,
    ) -> Result<Credentials, Fault> {
        let from = from.into();
        self.admit(from.ip).await?;
        let hash = decode(token).ok_or(Fault::Unauthorized)?;
        self.redeem_admitted(&hash, kind, from, None).await
    }

    /// Pair inside the signup transaction without an intermediate token.
    /// Only additional workspaces need a routing prefix.
    pub async fn first_device(
        conn: &mut sqlx::PgConnection,
        route: Option<&[u8]>,
        Contact { ip, client }: Contact,
    ) -> Result<Credentials, Fault> {
        let mut key = secret()?;
        if let Some(route) = route {
            key[..ROUTE_BYTES].copy_from_slice(route);
        }
        let id = sqlx::query_scalar(
            "INSERT INTO croffle.devices (kind, key_hash, last_ip, client) \
             VALUES ('device', $1, CAST($2::text AS inet), $3) RETURNING id",
        )
        .bind(digest(&key).as_slice())
        .bind(ip.to_canonical().to_string())
        .bind(client.map(|client| client.to_string()))
        .fetch_one(conn)
        .await?;
        Ok(Credentials {
            id,
            key: hex::encode(key),
            kind: Kind::Device,
        })
    }

    pub async fn redeem_admitted(
        &self,
        hash: &[u8; 32],
        kind: Kind,
        Contact { ip, client }: Contact,
        claim: Option<[u8; 32]>,
    ) -> Result<Credentials, Fault> {
        // A suspended account must not reveal whether a token is valid or
        // spend it. Device keys, in contrast, are checked before suspension.
        let key = self.credential().await.map_err(|fault| match fault {
            Fault::Forbidden => Fault::Unauthorized,
            other => other,
        })?;
        // Lock before checking the clock. The claim receipt and the new
        // device commit together, so retries cannot issue a second key.
        let mut tx = self.pool.begin().await?;
        let reusable: Option<bool> = sqlx::query_scalar(
            "SELECT reusable FROM croffle.pairing_tokens WHERE hash = $1 AND kind = $2 FOR UPDATE",
        )
        .bind(hash.as_slice())
        .bind(kind.as_str())
        .fetch_optional(&mut *tx)
        .await?;
        let id = if let Some(reusable) = reusable {
            let spent = if reusable {
                let claim = claim.ok_or(Fault::Unauthorized)?;
                sqlx::query(
                    "UPDATE croffle.pairing_tokens SET claim_hashes = array_append(claim_hashes, $2) \
                     WHERE hash = $1 AND (expires_at IS NULL OR expires_at > clock_timestamp()) \
                     AND NOT $2 = ANY(claim_hashes)",
                )
                .bind(hash.as_slice())
                .bind(claim.as_slice())
                .execute(&mut *tx)
                .await?
            } else {
                sqlx::query(
                    "DELETE FROM croffle.pairing_tokens WHERE hash = $1 \
                     AND (expires_at IS NULL OR expires_at > clock_timestamp())",
                )
                .bind(hash.as_slice())
                .execute(&mut *tx)
                .await?
            };
            if spent.rows_affected() != 1 {
                return Err(Fault::Unauthorized);
            }
            let id = sqlx::query_scalar(
                "INSERT INTO croffle.devices (kind, key_hash, last_ip, client) \
                 VALUES ($1, $2, CAST($3::text AS inet), CASE WHEN $1 = 'device' THEN $4::text END) \
                 RETURNING id",
            )
            .bind(kind.as_str())
            .bind(digest(&key).as_slice())
            .bind(ip.to_canonical().to_string())
            .bind(client.map(|client| client.to_string()))
            .fetch_one(&mut *tx)
            .await?;
            tx.commit().await?;
            id
        } else if kind == Kind::Node {
            tx.rollback().await?;
            self.redeem_linked(hash, &digest(&key), ip).await?
        } else {
            return Err(Fault::Unauthorized);
        };
        crate::changes::publish(&self.pool, croffle_proto::v1::RpcMethod::DevicesList);
        if kind == Kind::Device {
            crate::changes::publish(&self.pool, croffle_proto::v1::RpcMethod::LinksList);
        }
        if kind == Kind::Node {
            crate::changes::publish(&self.pool, croffle_proto::v1::RpcMethod::NodesList);
            crate::changes::publish(&self.pool, croffle_proto::v1::RpcMethod::LinkedNodeGet);
        }
        Ok(Credentials {
            id,
            key: hex::encode(key),
            kind,
        })
    }

    /// Consumes the linked node invite with digest `hash` and creates that
    /// node with the key digest `key`; `Unauthorized` without such an
    /// invite.
    async fn redeem_linked(
        &self,
        hash: &[u8; 32],
        key: &[u8; 32],
        ip: IpAddr,
    ) -> Result<i64, Fault> {
        let mut tx = self.pool.begin().await?;
        // Locked before the invite, in the order a revocation of the device
        // deletes the two.
        let device: i64 = sqlx::query_scalar(
            "SELECT d.id FROM croffle.devices d \
             JOIN croffle.linked_node_invites i ON i.device_id = d.id \
             WHERE i.hash = $1 AND d.kind = 'device' FOR NO KEY UPDATE OF d",
        )
        .bind(hash.as_slice())
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Fault::Unauthorized)?;
        // While waiting for the lock, the invite can have been used or
        // replaced.
        let node: i64 = sqlx::query_scalar(
            "WITH invite AS ( \
                 DELETE FROM croffle.linked_node_invites \
                 WHERE device_id = $1 AND hash = $2 AND expires_at > now() \
                 RETURNING device_id) \
             INSERT INTO croffle.devices (kind, key_hash, last_ip, linked_device_id) \
             SELECT 'node', $3, CAST($4::text AS inet), device_id FROM invite \
             RETURNING id",
        )
        .bind(device)
        .bind(hash.as_slice())
        .bind(key.as_slice())
        .bind(ip.to_canonical().to_string())
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Fault::Unauthorized)?;
        tx.commit().await?;
        Ok(node)
    }

    /// Authenticates a device key. Unknown, malformed, and revoked keys
    /// are all `Unauthorized`.
    pub async fn verify(&self, key: &str) -> Result<Principal, Fault> {
        let hash = decode(key).ok_or(Fault::Unauthorized)?;
        let (id, node): (i64, bool) =
            sqlx::query_as("SELECT id, kind = 'node' FROM croffle.devices WHERE key_hash = $1")
                .bind(hash.as_slice())
                .fetch_optional(&self.pool)
                .await?
                .ok_or(Fault::Unauthorized)?;
        self.active().await?;
        Ok(Principal {
            id,
            kind: Kind::from_node(node),
        })
    }

    /// Confirms that `device_id` is still active and of `kind`: unknown or
    /// revoked is `Unauthorized`, another kind is `Forbidden`.
    pub async fn check(&self, device_id: i64, kind: Kind) -> Result<(), Fault> {
        let node: bool =
            sqlx::query_scalar("SELECT kind = 'node' FROM croffle.devices WHERE id = $1")
                .bind(device_id)
                .fetch_optional(&self.pool)
                .await?
                .ok_or(Fault::Unauthorized)?;
        if Kind::from_node(node) == kind {
            self.active().await
        } else {
            Err(Fault::Forbidden)
        }
    }

    /// Records an authenticated connection of `device_id` from `from`:
    /// replaces its address, for a device its client (cleared when
    /// unrecognized), and for a node its `hostname` (cleared when `None`),
    /// and sets the connection time. A revoked or unknown row is left alone
    /// and is `Unauthorized`.
    pub async fn connected(
        &self,
        device_id: i64,
        from: impl Into<Contact>,
        hostname: Option<&str>,
    ) -> Result<(), Fault> {
        self.record_connection(device_id, from.into(), hostname, false)
            .await
            .map(drop)
    }

    /// Records metadata before RPC Ready when the row is immediately writable.
    /// A secure operation may hold a device share lock until its value reaches
    /// a node; that must not prevent a fresh connection from requesting a lock
    /// or revocation. `false` defers metadata only, never authentication.
    pub async fn try_connected(
        &self,
        device_id: i64,
        from: impl Into<Contact>,
        hostname: Option<&str>,
    ) -> Result<bool, Fault> {
        self.record_connection(device_id, from.into(), hostname, true)
            .await
    }

    async fn record_connection(
        &self,
        device_id: i64,
        from: Contact,
        hostname: Option<&str>,
        skip_locked: bool,
    ) -> Result<bool, Fault> {
        let Contact { ip, client } = from;
        let (updated, present): (bool, bool) = sqlx::query_as(
            "WITH candidate AS MATERIALIZED ( \
                 SELECT id FROM croffle.devices WHERE id = $1 AND $5 \
                 FOR NO KEY UPDATE SKIP LOCKED \
             ), updated AS ( \
                 UPDATE croffle.devices \
                 SET last_ip = CAST($2::text AS inet), \
                     client = CASE WHEN kind = 'device' THEN $3::text END, \
                     hostname = CASE WHEN kind = 'node' THEN $4::text END, \
                     last_connected_at = now() \
                 WHERE id = $1 AND (NOT $5 OR id IN (SELECT id FROM candidate)) \
                 RETURNING id \
             ) \
             SELECT EXISTS (SELECT 1 FROM updated), \
                    EXISTS (SELECT 1 FROM croffle.devices WHERE id = $1)",
        )
        .bind(device_id)
        .bind(ip.to_canonical().to_string())
        .bind(client.map(|client| client.to_string()))
        .bind(hostname)
        .bind(skip_locked)
        .fetch_one(&self.pool)
        .await?;
        if !updated && (!skip_locked || !present) {
            return Err(Fault::Unauthorized);
        }
        if updated {
            crate::changes::publish(&self.pool, croffle_proto::v1::RpcMethod::DevicesList);
        }
        Ok(updated)
    }

    /// Revokes a device or node for good, by the operator or from the app
    /// by an authenticated device: deletes its row, key digest and details
    /// included, and with a node its grant, with a device its linked node
    /// and links it issued, including any with unknown pre-upgrade issuers.
    /// Its ID stays only as an actor in history. Repeating it, also
    /// concurrently, succeeds again; an ID that was never paired is
    /// `Invalid`.
    pub async fn revoke(&self, device_id: i64) -> Result<(), Fault> {
        // Its schedules go with it, which unlinks the chats they opened.
        // Unlink those before, on their own: a turn holds its chat while it
        // waits for its device, others the device while they wait for a chat,
        // so holding both kinds of rows here could deadlock either way.
        sqlx::query(
            "UPDATE croffle.session_records SET schedule_id = NULL WHERE id IN (\
                 SELECT s.id FROM croffle.session_records s \
                 JOIN croffle.schedules c ON c.id = s.schedule_id \
                 WHERE c.device_id = $1 ORDER BY s.id FOR NO KEY UPDATE OF s)",
        )
        .bind(device_id)
        .execute(&self.pool)
        .await?;
        let mut tx = self.pool.begin().await?;
        // Every part reads the rows as they were before the deletion.
        let (known, scheduled, device): (bool, bool, bool) = sqlx::query_as(
            "WITH gone AS (DELETE FROM croffle.devices WHERE id = $1 RETURNING kind) \
             SELECT EXISTS (SELECT 1 FROM gone) \
                 OR EXISTS (SELECT 1 FROM croffle.actors WHERE id = $1 AND id > 0), \
                 EXISTS (SELECT 1 FROM croffle.schedules WHERE device_id = $1), \
                 EXISTS (SELECT 1 FROM gone WHERE kind = 'device')",
        )
        .bind(device_id)
        .fetch_one(&mut *tx)
        .await?;
        // A late answer cannot start work sponsored by a revoked device.
        sqlx::query(
            "UPDATE croffle.asking a SET answers = NULL, prior_calls = '' FROM croffle.event_records e \
             WHERE a.answer_cursor = e.cursor AND e.actor_id = $1 AND a.answers IS NOT NULL \
               AND a.resume_turn IS NULL AND a.expires_at IS NULL",
        )
        .bind(device_id)
        .execute(&mut *tx)
        .await?;
        if scheduled {
            events::append_in(&mut tx, device_id, events::schedules_changed()).await?;
        }
        let mut managers = Vec::new();
        if device {
            sqlx::query("DELETE FROM croffle.pairing_tokens WHERE issued_by_device = $1 OR created_at IS NULL")
                .bind(device_id)
                .execute(&mut *tx)
                .await?;
            let account = crate::accounts::member_id(&self.pool);
            // Directory invitations and local tokens must disappear in
            // one commit. No workspace-local reads follow this switch.
            sqlx::query("SET LOCAL croffle.workspace = 'primary'")
                .execute(&mut *tx)
                .await?;
            let removed = sqlx::query(
                "DELETE FROM croffle.member_invites \
                 WHERE invited_by = COALESCE($1, (SELECT id FROM croffle.users WHERE is_primary)) \
                 AND (issued_by_device = $2 OR issued_by_device IS NULL)",
            )
            .bind(account)
            .bind(device_id)
            .execute(&mut *tx)
            .await?;
            if removed.rows_affected() > 0 {
                managers = crate::changes::managers(&mut tx).await?;
            }
        }
        tx.commit().await?;
        if device {
            crate::changes::publish(&self.pool, croffle_proto::v1::RpcMethod::LinksList);
            if let Some(accounts) = &self.accounts {
                for id in managers {
                    accounts.changed(&id, croffle_proto::v1::RpcMethod::LinksList);
                }
            }
        }
        if known {
            crate::changes::publish(&self.pool, croffle_proto::v1::RpcMethod::DeviceRevoke);
            Ok(())
        } else {
            Err(Fault::Invalid)
        }
    }

    /// Every active device and node, oldest first, for the operator and
    /// for authenticated devices in the app.
    pub async fn devices(&self) -> Result<Vec<DeviceInfo>, Fault> {
        let rows: Vec<ListedRow> = sqlx::query_as(
            "SELECT id, kind = 'node', \
                    floor(extract(epoch FROM created_at) * 1000)::bigint, \
                    host(last_ip), client, \
                    floor(extract(epoch FROM last_connected_at) * 1000)::bigint, \
                    name, hostname, linked_device_id \
             FROM croffle.devices ORDER BY id",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(DeviceInfo::from).collect())
    }

    /// Counts one redemption attempt from `ip`, or refuses it with
    /// `Limited` when the source or the engine as a whole used up the
    /// current window. Refused attempts are not counted.
    pub async fn admit(&self, ip: IpAddr) -> Result<(), Fault> {
        let source = source(ip);
        let pool = self.accounts.as_ref().map_or(&self.pool, Accounts::control);
        let mut tx = pool.begin().await?;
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
             ON CONFLICT ON CONSTRAINT pair_attempts_pkey DO UPDATE SET attempts = a.attempts + 1",
        )
        .bind(source.as_slice())
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }
}

pub fn secret() -> Result<[u8; SECRET_BYTES], Fault> {
    let mut bytes = [0; SECRET_BYTES];
    getrandom::fill(&mut bytes).map_err(|_| Fault::Unavailable)?;
    Ok(bytes)
}

pub fn digest(secret: &[u8]) -> [u8; 32] {
    Sha256::digest(secret).into()
}

/// Digest of a token or key in its only accepted form: exactly 64
/// lowercase hex characters.
pub fn decode(text: &str) -> Option<[u8; 32]> {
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
pub fn source(ip: IpAddr) -> [u8; 16] {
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
