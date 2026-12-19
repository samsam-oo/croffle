//! Pairing and device authentication against a real database.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use croffle_engine::Fault;
use croffle_engine::auth::{Auth, Credentials, DeviceInfo, Kind, Principal};
use croffle_engine::db;
use sqlx::PgPool;

use crate::support::TestDb;

struct Setup {
    db: TestDb,
    pool: PgPool,
    auth: Auth,
}

impl Setup {
    async fn start() -> Self {
        let db = TestDb::create().await;
        let pool = db.pool().await;
        db::migrate(&pool).await.expect("migrate test database");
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

    async fn count(&self, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql)
            .fetch_one(&self.pool)
            .await
            .expect("count rows")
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
        s.auth.devices().await,
        Ok(vec![
            DeviceInfo {
                id: device.id,
                kind: Kind::Device,
                revoked: false
            },
            DeviceInfo {
                id: node.id,
                kind: Kind::Node,
                revoked: false
            },
        ])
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
        assert_eq!(
            s.auth.devices().await,
            Ok(paired.clone()),
            "a refused kind creates no device"
        );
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
        paired.push(DeviceInfo {
            id: credentials.id,
            kind,
            revoked: false,
        });
    }
    assert_eq!(s.auth.devices().await, Ok(paired));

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
    assert_eq!(
        s.auth.devices().await,
        Ok(vec![DeviceInfo {
            id: paired[0].id,
            kind: Kind::Node,
            revoked: false
        }])
    );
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

    let revoked = DeviceInfo {
        id: a.id,
        kind: Kind::Device,
        revoked: true,
    };
    assert_eq!(s.auth.revoke(a.id).await, Ok(revoked));
    assert_eq!(s.auth.verify(&a.key).await, Err(Fault::Unauthorized));
    assert_eq!(
        s.auth.check(a.id, Kind::Device).await,
        Err(Fault::Unauthorized)
    );
    assert_eq!(
        s.auth.revoke(a.id).await,
        Ok(revoked),
        "revoking is idempotent"
    );
    assert_eq!(s.auth.verify(&a.key).await, Err(Fault::Unauthorized));

    // Other devices are unaffected.
    assert_eq!(
        s.auth.verify(&b.key).await,
        Ok(Principal {
            id: b.id,
            kind: Kind::Device
        })
    );
    assert_eq!(
        s.auth.devices().await,
        Ok(vec![
            DeviceInfo {
                id: a.id,
                kind: Kind::Device,
                revoked: true
            },
            DeviceInfo {
                id: b.id,
                kind: Kind::Device,
                revoked: false
            },
        ])
    );
    s.finish().await;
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
