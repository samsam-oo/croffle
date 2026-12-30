//! Pairing and device authentication against a real database.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use croffle_engine::Fault;
use croffle_engine::auth::{Auth, Contact, Credentials, DeviceInfo, Kind, Principal};
use croffle_engine::db;
use croffle_engine::db::PgPool;
use croffle_engine::events::Events;
use croffle_engine::node_wire::SHELL;
use croffle_engine::nodes::{self, Hub};
use croffle_engine::user_agent::Client;
use croffle_proto::v1;
use sqlx::AssertSqlSafe;

use crate::support::{self, TestDb};

const CHROME_ON_MACOS: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) \
    AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const FIREFOX_ON_LINUX: &str =
    "Mozilla/5.0 (X11; Linux x86_64; rv:133.0) Gecko/20100101 Firefox/133.0";

struct Setup {
    db: TestDb,
    pool: PgPool,
    auth: Auth,
}

impl Setup {
    async fn start() -> Self {
        let db = TestDb::migrated().await;
        let pool = db.pool().await;
        let auth = Auth::new(pool.clone());
        Self { db, pool, auth }
    }

    async fn pair(&self, kind: Kind) -> Credentials {
        let token = self.auth.issue(kind).await.expect("issue token");
        self.auth
            .redeem(&token, kind, v4(200))
            .await
            .expect("redeem token")
    }

    /// Every active device and node as `(id, kind)`, oldest first.
    async fn listed(&self) -> Vec<(i64, Kind)> {
        self.auth
            .devices()
            .await
            .expect("list devices")
            .into_iter()
            .map(|device| (device.id, device.kind))
            .collect()
    }

    /// The listed device or node `id`.
    async fn device(&self, id: i64) -> DeviceInfo {
        self.auth
            .devices()
            .await
            .expect("list devices")
            .into_iter()
            .find(|device| device.id == id)
            .expect("the device is listed")
    }

    async fn count(&self, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql)
            .fetch_one(&self.pool)
            .await
            .expect("count rows")
    }

    /// How many rows of the `croffle` table `table` name `id` in `column`.
    async fn rows(&self, table: &str, column: &str, id: i64) -> i64 {
        rows(&self.pool, table, column, id).await
    }

    async fn finish(self) {
        self.pool.close().await;
        self.db.drop_database().await;
    }
}

/// Documentation addresses (RFC 5737, RFC 3849).
fn v4(last: u8) -> IpAddr {
    IpAddr::V4(Ipv4Addr::new(192, 0, 2, last))
}

fn v6(subnet: u16, host: u16) -> IpAddr {
    IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0, subnet, 0, 0, 0, host))
}

/// How many rows of the `croffle` table `table` name `id` in `column`.
async fn rows(pool: &PgPool, table: &str, column: &str, id: i64) -> i64 {
    sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT count(*) FROM croffle.{table} WHERE {column} = $1"
    )))
    .bind(id)
    .fetch_one(pool)
    .await
    .expect("count rows")
}

/// Every registered actor ID, ascending.
async fn actors(pool: &PgPool) -> Vec<i64> {
    sqlx::query_scalar("SELECT id FROM croffle.actors ORDER BY id")
        .fetch_all(pool)
        .await
        .expect("read actors")
}

/// A chat message event with `text`.
fn message(text: &str) -> v1::Event {
    v1::Event {
        kind: "user".to_owned(),
        bot_id: 1,
        session_id: 1,
        text: text.to_owned(),
        ..v1::Event::default()
    }
}

/// Counts the device rows that still hold the digest of `key`.
async fn key_rows(pool: &PgPool, key: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM croffle.devices WHERE key_hash = sha256(decode($1, 'hex'))",
    )
    .bind(key)
    .fetch_one(pool)
    .await
    .expect("scan device rows")
}

/// A request from `ip` with `user_agent`.
fn contact(ip: IpAddr, user_agent: &str) -> Contact {
    Contact {
        ip,
        client: Client::from_user_agent(user_agent),
    }
}

fn garbage() -> String {
    "00".repeat(32)
}

fn assert_secret(text: &str) {
    assert_eq!(text.len(), 64);
    assert!(text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
}

/// Waits until at least 15 s remain in the limiter's one-minute window, so
/// a test's attempts all fall into one window.
async fn fresh_window(pool: &PgPool) {
    let elapsed: f64 = sqlx::query_scalar(
        "SELECT extract(epoch FROM now() - date_bin('1 minute', now(), timestamptz 'epoch'))::float8",
    )
    .fetch_one(pool)
    .await
    .expect("read window position");
    if elapsed > 45.0 {
        tokio::time::sleep(Duration::from_secs_f64(60.1 - elapsed)).await;
    }
}

#[tokio::test]
async fn pairing_issues_keys_of_the_token_kind() {
    let s = Setup::start().await;

    let token = s.auth.issue(Kind::Device).await.expect("issue");
    assert_secret(&token);
    let device = s
        .auth
        .redeem(&token, Kind::Device, v4(1))
        .await
        .expect("redeem");
    assert!(device.id > 0);
    assert_eq!(device.kind, Kind::Device);
    assert_secret(&device.key);
    assert_ne!(device.key, token);
    assert!(
        !format!("{device:?}").contains(&device.key),
        "Debug hides the key"
    );
    assert_eq!(
        s.auth.redeem(&token, Kind::Device, v4(1)).await.err(),
        Some(Fault::Unauthorized),
        "a token is single-use"
    );
    assert_eq!(
        s.auth.verify(&device.key).await,
        Ok(Principal {
            id: device.id,
            kind: Kind::Device
        })
    );

    let token = s.auth.issue(Kind::Node).await.expect("issue");
    let node = s
        .auth
        .redeem(&token, Kind::Node, v4(1))
        .await
        .expect("redeem");
    assert_eq!(node.kind, Kind::Node);
    assert_ne!(node.id, device.id);
    assert_eq!(
        s.auth.verify(&node.key).await,
        Ok(Principal {
            id: node.id,
            kind: Kind::Node
        })
    );

    // Neither kind can act as the other.
    assert_eq!(s.auth.check(device.id, Kind::Device).await, Ok(()));
    assert_eq!(s.auth.check(node.id, Kind::Node).await, Ok(()));
    assert_eq!(
        s.auth.check(node.id, Kind::Device).await,
        Err(Fault::Forbidden)
    );
    assert_eq!(
        s.auth.check(device.id, Kind::Node).await,
        Err(Fault::Forbidden)
    );

    assert_eq!(
        s.listed().await,
        [(device.id, Kind::Device), (node.id, Kind::Node)]
    );
    s.finish().await;
}

#[tokio::test]
async fn pairing_and_connections_record_contact_details() {
    let s = Setup::start().await;
    let start = support::database_millis(&s.pool).await;
    let token = s.auth.issue(Kind::Device).await.expect("issue");
    let device = s
        .auth
        .redeem(&token, Kind::Device, contact(v4(10), CHROME_ON_MACOS))
        .await
        .expect("redeem");
    let token = s.auth.issue(Kind::Node).await.expect("issue");
    let node = s
        .auth
        .redeem(&token, Kind::Node, contact(v6(7, 1), CHROME_ON_MACOS))
        .await
        .expect("redeem");
    let paired = support::database_millis(&s.pool).await;

    // Pairing records the address and a coarse client, but no connection;
    // nodes never record a client.
    let listed = s.auth.devices().await.expect("list devices");
    let [first, second] = listed.as_slice() else {
        panic!("two paired: {listed:?}");
    };
    assert!((start..=paired).contains(&first.paired_at), "{first:?}");
    assert_eq!(
        *first,
        DeviceInfo {
            id: device.id,
            kind: Kind::Device,
            paired_at: first.paired_at,
            last_ip: Some(v4(10)),
            client: Some("Chrome on macOS".to_owned()),
            last_connected_at: None,
            name: None,
            hostname: None,
            linked_device_id: None,
        }
    );
    assert!((start..=paired).contains(&second.paired_at), "{second:?}");
    assert_eq!(
        *second,
        DeviceInfo {
            id: node.id,
            kind: Kind::Node,
            paired_at: second.paired_at,
            last_ip: Some(v6(7, 1)),
            client: None,
            last_connected_at: None,
            name: None,
            hostname: None,
            linked_device_id: None,
        }
    );

    // A connection replaces the address and the client and leaves the
    // pairing time alone.
    s.auth
        .connected(device.id, contact(v6(8, 2), FIREFOX_ON_LINUX), None)
        .await
        .expect("record the connection");
    let connected = support::database_millis(&s.pool).await;
    let latest = s.device(device.id).await;
    assert!(
        latest
            .last_connected_at
            .is_some_and(|at| (paired..=connected).contains(&at)),
        "{latest:?}"
    );
    assert_eq!(
        latest,
        DeviceInfo {
            last_ip: Some(v6(8, 2)),
            client: Some("Firefox on Linux".to_owned()),
            last_connected_at: latest.last_connected_at,
            ..first.clone()
        }
    );
    // Without a recognized client the old one is not kept.
    s.auth
        .connected(device.id, v4(11), None)
        .await
        .expect("record the connection");
    let latest = s.device(device.id).await;
    assert_eq!(
        (latest.last_ip, latest.client.as_deref()),
        (Some(v4(11)), None)
    );
    s.auth
        .connected(node.id, contact(v4(12), FIREFOX_ON_LINUX), None)
        .await
        .expect("record the node connection");
    let linked = s.device(node.id).await;
    assert!(linked.last_connected_at.is_some(), "{linked:?}");
    assert_eq!(
        (linked.last_ip, linked.client.as_deref()),
        (Some(v4(12)), None)
    );

    // Revocation deletes the row with its details; a connection of the
    // removed device records nothing and brings nothing back.
    assert_eq!(s.auth.revoke(device.id).await, Ok(()));
    assert_eq!(
        s.auth
            .connected(device.id, contact(v4(13), CHROME_ON_MACOS), None)
            .await,
        Err(Fault::Unauthorized)
    );
    assert_eq!(s.rows("devices", "id", device.id).await, 0);
    assert_eq!(
        s.auth.connected(i64::MAX, v4(14), None).await,
        Err(Fault::Unauthorized)
    );
    assert_eq!(
        s.auth.devices().await,
        Ok(vec![linked]),
        "other rows are untouched"
    );
    s.finish().await;
}

#[tokio::test]
async fn tokens_redeem_only_as_their_own_kind() {
    let s = Setup::start().await;
    fresh_window(&s.pool).await;

    let mut paired = Vec::new();
    for (kind, other) in [(Kind::Device, Kind::Node), (Kind::Node, Kind::Device)] {
        let token = s.auth.issue(kind).await.expect("issue");
        assert_eq!(
            s.auth.redeem(&token, other, v4(1)).await.err(),
            Some(Fault::Unauthorized),
            "a {kind:?} token is refused as {other:?}"
        );
        assert_eq!(s.listed().await, paired, "a refused kind creates no device");
        assert_eq!(
            s.count("SELECT count(*) FROM croffle.pairing_tokens").await,
            1,
            "a refused kind leaves the token unused"
        );

        let credentials = s.auth.redeem(&token, kind, v4(1)).await.expect("redeem");
        assert_eq!(credentials.kind, kind);
        assert_eq!(
            s.auth.verify(&credentials.key).await,
            Ok(Principal {
                id: credentials.id,
                kind
            })
        );
        for replay in [kind, other] {
            assert_eq!(
                s.auth.redeem(&token, replay, v4(1)).await.err(),
                Some(Fault::Unauthorized),
                "a redeemed token is spent for every kind"
            );
        }
        paired.push((credentials.id, kind));
    }
    assert_eq!(s.listed().await, paired);

    // Refused kinds count against the limiter like unknown tokens: two
    // more exhaust the source, and then even the right kind is limited.
    assert_eq!(
        s.count("SELECT sum(attempts) FROM croffle.pair_attempts")
            .await,
        8
    );
    let token = s.auth.issue(Kind::Node).await.expect("issue");
    for _ in 0..2 {
        assert_eq!(
            s.auth.redeem(&token, Kind::Device, v4(1)).await.err(),
            Some(Fault::Unauthorized)
        );
    }
    assert_eq!(
        s.auth.redeem(&token, Kind::Node, v4(1)).await.err(),
        Some(Fault::Limited)
    );
    assert_eq!(
        s.count("SELECT count(*) FROM croffle.pairing_tokens").await,
        1
    );
    assert_eq!(s.auth.devices().await.map(|all| all.len()), Ok(2));
    s.finish().await;
}

#[tokio::test]
async fn secrets_are_stored_only_as_digests() {
    let s = Setup::start().await;

    let token = s.auth.issue(Kind::Device).await.expect("issue");
    let (digest, ttl): (bool, bool) = sqlx::query_as(
        "SELECT hash = sha256(decode($1, 'hex')), \
                expires_at > now() + interval '4 minutes' \
                AND expires_at <= now() + interval '5 minutes' \
         FROM croffle.pairing_tokens",
    )
    .bind(&token)
    .fetch_one(&s.pool)
    .await
    .expect("read token row");
    assert!(digest, "the token is stored as its SHA-256 digest");
    assert!(ttl, "the token lives five minutes");

    let device = s
        .auth
        .redeem(&token, Kind::Device, v4(1))
        .await
        .expect("redeem");
    let digest: bool =
        sqlx::query_scalar("SELECT key_hash = sha256(decode($1, 'hex')) FROM croffle.devices")
            .bind(&device.key)
            .fetch_one(&s.pool)
            .await
            .expect("read device row");
    assert!(digest, "the key is stored as its SHA-256 digest");
    assert_eq!(
        s.count("SELECT count(*) FROM croffle.pairing_tokens").await,
        0
    );

    // Neither secret appears in any row, as text or as raw bytes (bytea
    // renders as hex in a row's text form).
    for secret in [&token, &device.key] {
        let found: i64 = sqlx::query_scalar(
            "SELECT (SELECT count(*) FROM croffle.pairing_tokens t WHERE strpos(t::text, $1) > 0) \
                  + (SELECT count(*) FROM croffle.devices d WHERE strpos(d::text, $1) > 0)",
        )
        .bind(secret)
        .fetch_one(&s.pool)
        .await
        .expect("scan rows");
        assert_eq!(found, 0);
    }
    s.finish().await;
}

#[tokio::test]
async fn expired_tokens_are_refused_and_pruned() {
    let s = Setup::start().await;

    let token = s.auth.issue(Kind::Device).await.expect("issue");
    sqlx::query("UPDATE croffle.pairing_tokens SET expires_at = now() - interval '1 second'")
        .execute(&s.pool)
        .await
        .expect("expire token");
    assert_eq!(
        s.auth.redeem(&token, Kind::Device, v4(1)).await.err(),
        Some(Fault::Unauthorized)
    );

    let fresh = s.auth.issue(Kind::Device).await.expect("issue");
    assert_eq!(
        s.count("SELECT count(*) FROM croffle.pairing_tokens").await,
        1,
        "issuing prunes expired tokens"
    );
    assert_eq!(
        s.auth.redeem(&token, Kind::Device, v4(1)).await.err(),
        Some(Fault::Unauthorized)
    );
    s.auth
        .redeem(&fresh, Kind::Device, v4(1))
        .await
        .expect("redeem fresh");
    assert_eq!(s.auth.devices().await.map(|all| all.len()), Ok(1));
    s.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_redemptions_use_a_token_once() {
    let s = Setup::start().await;

    let token = s.auth.issue(Kind::Node).await.expect("issue");
    let tasks: Vec<_> = (1..=8)
        .map(|i| {
            let auth = s.auth.clone();
            let token = token.clone();
            tokio::spawn(async move { auth.redeem(&token, Kind::Node, v4(i)).await })
        })
        .collect();
    let mut paired = Vec::new();
    for task in tasks {
        match task.await.expect("task finished") {
            Ok(credentials) => paired.push(credentials),
            Err(fault) => assert_eq!(fault, Fault::Unauthorized),
        }
    }
    assert_eq!(paired.len(), 1, "exactly one redemption wins");
    assert_eq!(paired[0].kind, Kind::Node);
    assert_eq!(s.listed().await, [(paired[0].id, Kind::Node)]);
    s.finish().await;
}

#[tokio::test]
async fn invalid_and_revoked_credentials_are_refused() {
    let s = Setup::start().await;
    let a = s.pair(Kind::Device).await;
    let b = s.pair(Kind::Device).await;

    let token = s.auth.issue(Kind::Device).await.expect("issue");
    for key in [
        String::new(),
        a.key.to_uppercase(),
        a.key[..63].to_owned(),
        format!("{}0", a.key),
        format!("{} ", a.key),
        "ab".repeat(32),
        token.clone(),
    ] {
        assert_eq!(
            s.auth.verify(&key).await,
            Err(Fault::Unauthorized),
            "{key:?}"
        );
    }
    assert_eq!(
        s.auth.redeem(&a.key, Kind::Device, v4(1)).await.err(),
        Some(Fault::Unauthorized),
        "a key is not a pairing token"
    );
    for id in [0, -1, i64::MAX] {
        assert_eq!(
            s.auth.check(id, Kind::Device).await,
            Err(Fault::Unauthorized)
        );
        assert_eq!(s.auth.revoke(id).await, Err(Fault::Invalid));
    }

    assert_eq!(s.auth.revoke(a.id).await, Ok(()));
    assert_eq!(s.auth.verify(&a.key).await, Err(Fault::Unauthorized));
    assert_eq!(
        s.auth.check(a.id, Kind::Device).await,
        Err(Fault::Unauthorized)
    );
    assert_eq!(
        s.auth.revoke(a.id).await,
        Ok(()),
        "revoking a removed device succeeds again"
    );
    assert_eq!(s.auth.verify(&a.key).await, Err(Fault::Unauthorized));
    assert_eq!(key_rows(&s.pool, &a.key).await, 0, "no credential is left");

    // Other devices are unaffected.
    assert_eq!(
        s.auth.verify(&b.key).await,
        Ok(Principal {
            id: b.id,
            kind: Kind::Device
        })
    );
    assert_eq!(s.listed().await, [(b.id, Kind::Device)]);

    // A new pairing never takes the removed ID, and nothing can insert a
    // row under it again.
    let c = s.pair(Kind::Device).await;
    assert!(c.id > b.id, "{c:?}");
    assert_eq!(
        s.listed().await,
        [(b.id, Kind::Device), (c.id, Kind::Device)]
    );
    let reused = sqlx::query(
        "INSERT INTO croffle.devices (id, kind, key_hash) \
         OVERRIDING SYSTEM VALUE VALUES ($1, 'device', sha256(decode($2, 'hex')))",
    )
    .bind(a.id)
    .bind(&a.key)
    .execute(&s.pool)
    .await;
    assert!(reused.is_err(), "{reused:?}");
    assert_eq!(s.auth.verify(&a.key).await, Err(Fault::Unauthorized));
    assert_eq!(s.auth.revoke(a.id).await, Ok(()));
    s.finish().await;
}

/// A revocation deletes the device or node row, and with a node its
/// grant, while everything it did stays attributed to its ID. Concurrent
/// revocations of one ID all succeed.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn revocation_deletes_the_row_and_keeps_history() {
    let s = Setup::start().await;
    let (hub, events) = (Hub::default(), Events::new(s.pool.clone()));
    let device = s.pair(Kind::Device).await;
    let other = s.pair(Kind::Device).await;
    let node = s.pair(Kind::Node).await;
    sqlx::query("INSERT INTO croffle.bots (name, created_by) VALUES ('Helper', $1)")
        .bind(device.id)
        .execute(&s.pool)
        .await
        .expect("create a bot");
    let said = events
        .append(device.id, message("hello"))
        .await
        .expect("append an event");
    hub.set_scopes(&s.pool, device.id, node.id, SHELL, 0, None)
        .await
        .expect("grant from the app");

    let tasks: Vec<_> = (0..4)
        .map(|_| {
            let auth = s.auth.clone();
            tokio::spawn(async move { auth.revoke(device.id).await })
        })
        .collect();
    for task in tasks {
        assert_eq!(task.await.expect("task finished"), Ok(()));
    }
    assert_eq!(s.rows("devices", "id", device.id).await, 0);
    assert_eq!(key_rows(&s.pool, &device.key).await, 0);
    assert_eq!(
        s.listed().await,
        [(other.id, Kind::Device), (node.id, Kind::Node)]
    );
    // What the device did stays, under its ID.
    assert_eq!(s.rows("bots", "created_by", device.id).await, 1);
    assert_eq!(s.rows("node_grants", "granted_by", device.id).await, 1);
    assert_eq!(
        events.page(said.cursor - 1).await.expect("page events")[0],
        said
    );
    assert_eq!(actors(&s.pool).await, [device.id, other.id, node.id]);

    // A removed node takes its grant along.
    assert_eq!(s.auth.revoke(node.id).await, Ok(()));
    assert_eq!(s.rows("node_grants", "node_id", node.id).await, 0);
    assert_eq!(s.auth.verify(&node.key).await, Err(Fault::Unauthorized));
    assert_eq!(
        nodes::grant(&s.pool, node.id, SHELL).await,
        Err(Fault::Invalid)
    );
    assert_eq!(s.listed().await, [(other.id, Kind::Device)]);
    assert_eq!(actors(&s.pool).await, [device.id, other.id, node.id]);
    s.finish().await;
}

/// Setups of one device that run at once end with one linked node.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_setups_leave_one_linked_node() {
    let s = Setup::start().await;
    let device = s.pair(Kind::Device).await;

    let tasks: Vec<_> = (0..8)
        .map(|host| {
            let auth = s.auth.clone();
            tokio::spawn(async move {
                match auth.invite_linked_node(device.id).await {
                    Ok(token) => auth.redeem(&token, Kind::Node, v4(host)).await,
                    Err(fault) => Err(fault),
                }
            })
        })
        .collect();
    let mut nodes = Vec::new();
    for task in tasks {
        match task.await.expect("task finished") {
            Ok(node) => nodes.push(node.id),
            // Linked already, or its invite was replaced by a later one.
            Err(fault) => assert!(
                matches!(fault, Fault::Conflict | Fault::Unauthorized),
                "{fault:?}"
            ),
        }
    }
    assert_eq!(nodes.len(), 1, "{nodes:?}");
    assert_eq!(s.auth.linked_node(device.id).await, Ok(Some(nodes[0])));
    assert_eq!(
        s.listed().await,
        [(device.id, Kind::Device), (nodes[0], Kind::Node)]
    );
    assert_eq!(
        s.auth.invite_linked_node(device.id).await,
        Err(Fault::Conflict)
    );
    s.finish().await;
}

/// A device revoked while its linked node pairs never leaves that node
/// behind, whichever comes first.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_revoked_device_leaves_no_linked_node_behind() {
    let s = Setup::start().await;
    for host in 0..8 {
        let token = s.auth.issue(Kind::Device).await.expect("issue token");
        let device = s
            .auth
            .redeem(&token, Kind::Device, v4(host))
            .await
            .expect("redeem token");
        let invite = s
            .auth
            .invite_linked_node(device.id)
            .await
            .expect("invite the linked node");
        let pairing = tokio::spawn({
            let auth = s.auth.clone();
            async move { auth.redeem(&invite, Kind::Node, v4(host)).await }
        });
        assert_eq!(s.auth.revoke(device.id).await, Ok(()));
        match pairing.await.expect("task finished") {
            Ok(node) => assert_eq!(s.auth.verify(&node.key).await, Err(Fault::Unauthorized)),
            Err(fault) => assert_eq!(fault, Fault::Unauthorized),
        }
        assert!(s.listed().await.is_empty());
    }
    s.finish().await;
}

/// Engines from before the purge write devices with plain SQL and revoke
/// by setting `revoked_at`. During a rolling upgrade such a row is still
/// registered as an actor, and such a revocation deletes it.
#[tokio::test]
async fn old_style_writes_register_and_revoke_devices() {
    let s = Setup::start().await;
    let kept = s.pair(Kind::Device).await;
    let key = "ab".repeat(32);
    let old: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.devices (kind, key_hash) \
         VALUES ('device', sha256(decode($1, 'hex'))) RETURNING id",
    )
    .bind(&key)
    .fetch_one(&s.pool)
    .await
    .expect("insert as an old engine");
    assert_eq!(actors(&s.pool).await, [kept.id, old]);
    assert_eq!(
        s.auth.verify(&key).await,
        Ok(Principal {
            id: old,
            kind: Kind::Device
        })
    );
    let said = Events::new(s.pool.clone())
        .append(old, message("before"))
        .await
        .expect("append an event");

    sqlx::query("UPDATE croffle.devices SET revoked_at = now() WHERE id = $1")
        .bind(old)
        .execute(&s.pool)
        .await
        .expect("revoke as an old engine");
    assert_eq!(s.rows("devices", "id", old).await, 0);
    assert_eq!(key_rows(&s.pool, &key).await, 0);
    assert_eq!(s.auth.verify(&key).await, Err(Fault::Unauthorized));
    assert_eq!(s.listed().await, [(kept.id, Kind::Device)]);
    assert_eq!(s.rows("events", "actor_id", old).await, 1, "{said:?}");
    assert_eq!(s.auth.revoke(old).await, Ok(()));
    assert_eq!(actors(&s.pool).await, [kept.id, old]);
    s.finish().await;
}

/// Last migration that kept revoked devices.
const BEFORE_PURGE: i64 = 22;

/// A device or node row of `kind` with `key`, revoked or not, written as
/// an engine from before the purge did, with the details of 0022.
async fn old_device(pool: &PgPool, kind: &str, key: &str, revoked: bool) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO croffle.devices (kind, key_hash, revoked_at, last_ip, client) \
         VALUES ($1, sha256(decode($2, 'hex')), CASE WHEN $3 THEN now() END, \
                 inet '192.0.2.9', CASE WHEN $1 = 'device' THEN 'Chrome on macOS' END) \
         RETURNING id",
    )
    .bind(kind)
    .bind(key)
    .bind(revoked)
    .fetch_one(pool)
    .await
    .expect("insert a device")
}

/// The upgrade deletes revoked devices and nodes, with their keys,
/// details, and node grants, and keeps everything they did attributed.
#[tokio::test]
async fn upgrade_purges_revoked_devices_and_keeps_history() {
    let test_db = TestDb::create().await;
    let pool = test_db.pool().await;
    db::migrator()
        .run_to(BEFORE_PURGE, pool.raw())
        .await
        .expect("migrate to before the purge");
    let (active_key, revoked_key) = ("1a".repeat(32), "2b".repeat(32));
    let active = old_device(&pool, "device", &active_key, false).await;
    let revoked = old_device(&pool, "device", &revoked_key, true).await;
    let gone_node = old_device(&pool, "node", &"3c".repeat(32), true).await;
    let kept_node = old_device(&pool, "node", &"4d".repeat(32), false).await;
    sqlx::query(
        "INSERT INTO croffle.node_grants (node_id, scopes, granted_by) \
         VALUES ($1, 1, $3), ($2, 1, $3)",
    )
    .bind(gone_node)
    .bind(kept_node)
    .bind(revoked)
    .execute(&pool)
    .await
    .expect("grant both nodes");
    sqlx::query(
        "INSERT INTO croffle.events (actor_id, kind, bot_id, session_id, approval_id, text) \
         VALUES ($1, 'message', 0, 0, 0, 'before')",
    )
    .bind(revoked)
    .execute(&pool)
    .await
    .expect("record an event");
    sqlx::query("INSERT INTO croffle.bots (name, created_by) VALUES ('Helper', $1)")
        .bind(revoked)
        .execute(&pool)
        .await
        .expect("create a bot");

    db::migrate(&pool).await.expect("upgrade the database");
    let auth = Auth::new(pool.clone());
    let listed: Vec<(i64, Kind)> = auth
        .devices()
        .await
        .expect("list devices")
        .into_iter()
        .map(|device| (device.id, device.kind))
        .collect();
    assert_eq!(listed, [(active, Kind::Device), (kept_node, Kind::Node)]);
    assert_eq!(key_rows(&pool, &revoked_key).await, 0);
    let stamped: i64 =
        sqlx::query_scalar("SELECT count(*) FROM croffle.devices WHERE revoked_at IS NOT NULL")
            .fetch_one(&pool)
            .await
            .expect("count revoked rows");
    assert_eq!(stamped, 0);
    assert_eq!(
        auth.verify(&active_key).await,
        Ok(Principal {
            id: active,
            kind: Kind::Device
        })
    );
    assert_eq!(auth.verify(&revoked_key).await, Err(Fault::Unauthorized));
    assert_eq!(actors(&pool).await, [active, revoked, gone_node, kept_node]);
    assert_eq!(rows(&pool, "node_grants", "node_id", gone_node).await, 0);
    assert_eq!(rows(&pool, "node_grants", "node_id", kept_node).await, 1);
    assert_eq!(rows(&pool, "node_grants", "granted_by", revoked).await, 1);
    assert_eq!(rows(&pool, "events", "actor_id", revoked).await, 1);
    assert_eq!(rows(&pool, "bots", "created_by", revoked).await, 1);
    // Only the workspace-local ID survives. Its scope identifies no device.
    let columns: Vec<String> = sqlx::query_scalar(
        "SELECT column_name::text FROM information_schema.columns \
         WHERE table_schema = 'croffle' AND table_name = 'actors' ORDER BY column_name",
    )
    .fetch_all(&pool)
    .await
    .expect("read actor columns");
    assert_eq!(columns, ["id", "workspace_id"]);
    // Purged IDs revoke again as removed; never-paired ones stay unknown.
    for id in [revoked, gone_node] {
        assert_eq!(auth.revoke(id).await, Ok(()));
    }
    assert_eq!(auth.revoke(kept_node + 1).await, Err(Fault::Invalid));
    pool.close().await;
    test_db.drop_database().await;
}

#[tokio::test]
async fn pairing_attempts_are_limited_per_source() {
    let s = Setup::start().await;
    fresh_window(&s.pool).await;
    let token = s.auth.issue(Kind::Device).await.expect("issue");

    for _ in 0..10 {
        assert_eq!(
            s.auth.redeem(&garbage(), Kind::Device, v4(1)).await.err(),
            Some(Fault::Unauthorized)
        );
    }
    // The depleted source is refused even with the right token, also in
    // IPv4-mapped form, and the token stays unused.
    let mapped = IpAddr::V6(Ipv4Addr::new(192, 0, 2, 1).to_ipv6_mapped());
    for ip in [v4(1), mapped] {
        assert_eq!(
            s.auth.redeem(&token, Kind::Device, ip).await.err(),
            Some(Fault::Limited)
        );
    }
    assert_eq!(
        s.count("SELECT count(*) FROM croffle.pairing_tokens").await,
        1
    );
    assert_eq!(
        s.count("SELECT sum(attempts) FROM croffle.pair_attempts")
            .await,
        10,
        "refused attempts are not counted"
    );

    // Other sources still have their own budget.
    assert_eq!(
        s.auth.redeem(&garbage(), Kind::Device, v4(2)).await.err(),
        Some(Fault::Unauthorized)
    );

    // The next window starts over and drops the old rows.
    sqlx::query(
        "UPDATE croffle.pair_attempts SET window_start = window_start - interval '1 minute'",
    )
    .execute(&s.pool)
    .await
    .expect("age window");
    s.auth
        .redeem(&token, Kind::Device, v4(1))
        .await
        .expect("redeem");
    assert_eq!(
        s.count("SELECT count(*) FROM croffle.pair_attempts").await,
        1
    );
    s.finish().await;
}

#[tokio::test]
async fn ipv6_sources_share_their_64_prefix() {
    let s = Setup::start().await;
    fresh_window(&s.pool).await;

    for host in 1..=10 {
        assert_eq!(
            s.auth
                .redeem(&garbage(), Kind::Device, v6(0, host))
                .await
                .err(),
            Some(Fault::Unauthorized)
        );
    }
    assert_eq!(
        s.auth
            .redeem(&garbage(), Kind::Device, v6(0, 0xffff))
            .await
            .err(),
        Some(Fault::Limited)
    );
    assert_eq!(
        s.auth
            .redeem(&garbage(), Kind::Device, v6(1, 1))
            .await
            .err(),
        Some(Fault::Unauthorized)
    );
    s.finish().await;
}

#[tokio::test]
async fn pairing_attempts_are_limited_globally() {
    let s = Setup::start().await;
    fresh_window(&s.pool).await;
    let token = s.auth.issue(Kind::Device).await.expect("issue");

    for source in 1..=10 {
        for _ in 0..10 {
            assert_eq!(
                s.auth
                    .redeem(&garbage(), Kind::Device, v4(source))
                    .await
                    .err(),
                Some(Fault::Unauthorized)
            );
        }
    }
    assert_eq!(
        s.auth.redeem(&token, Kind::Device, v4(11)).await.err(),
        Some(Fault::Limited)
    );
    assert_eq!(
        s.count("SELECT count(*) FROM croffle.pair_attempts").await,
        10,
        "a refused source adds no row"
    );
    assert_eq!(
        s.count("SELECT count(*) FROM croffle.pairing_tokens").await,
        1
    );
    s.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_attempts_cannot_exceed_the_limit() {
    let s = Setup::start().await;
    fresh_window(&s.pool).await;

    let tasks: Vec<_> = (0..20)
        .map(|_| {
            let auth = s.auth.clone();
            tokio::spawn(async move { auth.redeem(&garbage(), Kind::Device, v4(1)).await.err() })
        })
        .collect();
    let (mut refused, mut limited) = (0, 0);
    for task in tasks {
        match task.await.expect("task finished") {
            Some(Fault::Unauthorized) => refused += 1,
            Some(Fault::Limited) => limited += 1,
            other => panic!("unexpected outcome {other:?}"),
        }
    }
    assert_eq!((refused, limited), (10, 10));
    s.finish().await;
}
