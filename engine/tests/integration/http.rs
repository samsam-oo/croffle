//! HTTP behavior of the engine against a real database.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use croffle_engine::auth::{Auth, Kind};
use croffle_engine::{db, healthcheck};

use crate::support::{self, FAKE_PASSWORD, Harness, TestDb, TestServer};

const READY: &str = r#"{"status":"ok"}"#;
const UNAVAILABLE: &str = r#"{"status":"unavailable"}"#;

#[tokio::test]
async fn healthz_reports_a_ready_database() {
    let harness = Harness::start().await;

    support::get(harness.addr(), "/healthz")
        .await
        .assert_json(200, READY);

    let head = support::request(harness.addr(), "HEAD", "/healthz", &[]).await;
    assert_eq!(head.status, 200, "{head:?}");
    assert_eq!(head.body, "", "{head:?}");
    head.assert_security_headers();

    // An explicitly empty body is not a body.
    support::request(harness.addr(), "GET", "/healthz", &["Content-Length: 0"])
        .await
        .assert_json(200, READY);

    harness.finish().await;
}

#[tokio::test]
async fn healthz_takes_no_query() {
    let harness = Harness::start().await;
    for target in ["/healthz?", "/healthz?verbose=1", "/healthz?a=%00"] {
        support::get(harness.addr(), target)
            .await
            .assert_json(400, r#"{"error":"bad_request"}"#);
    }
    harness.finish().await;
}

#[tokio::test]
async fn unknown_paths_are_not_found() {
    let harness = Harness::start().await;
    for target in [
        "/",
        "/healthz/",
        "//healthz",
        "/HEALTHZ",
        "/healthz.json",
        "/api/healthz",
        "/%2e%2e/healthz",
        "/../healthz",
        "/index.html",
    ] {
        support::get(harness.addr(), target)
            .await
            .assert_json(404, r#"{"error":"not_found"}"#);
    }
    // Unknown paths stay 404 for every method.
    support::request(harness.addr(), "DELETE", "/admin", &[])
        .await
        .assert_json(404, r#"{"error":"not_found"}"#);
    harness.finish().await;
}

#[tokio::test]
async fn other_methods_are_not_allowed() {
    let harness = Harness::start().await;
    for method in [
        "POST", "PUT", "DELETE", "PATCH", "OPTIONS", "TRACE", "PURGE",
    ] {
        let response = support::request(harness.addr(), method, "/healthz", &[]).await;
        response.assert_json(405, r#"{"error":"method_not_allowed"}"#);
        assert_eq!(response.header("allow"), Some("GET,HEAD"), "{method}");
    }
    harness.finish().await;
}

#[tokio::test]
async fn cross_origin_requests_get_no_cors_grant() {
    let harness = Harness::start().await;

    let preflight = support::request(
        harness.addr(),
        "OPTIONS",
        "/healthz",
        &[
            "Origin: https://attacker.example.com",
            "Access-Control-Request-Method: GET",
            "Access-Control-Request-Headers: authorization",
        ],
    )
    .await;
    preflight.assert_json(405, r#"{"error":"method_not_allowed"}"#);

    support::request(
        harness.addr(),
        "GET",
        "/healthz",
        &["Origin: https://attacker.example.com"],
    )
    .await
    .assert_json(200, READY);

    harness.finish().await;
}

#[tokio::test]
async fn request_bodies_are_rejected() {
    let harness = Harness::start().await;
    let too_large = r#"{"error":"payload_too_large"}"#;
    // Only the head is sent: the server must refuse before reading a body.
    for (method, target, header) in [
        ("GET", "/healthz", "Content-Length: 5"),
        ("POST", "/healthz", "Content-Length: 5"),
        ("GET", "/healthz", "Transfer-Encoding: chunked"),
        ("PUT", "/nowhere", "Content-Length: 1048576"),
    ] {
        support::request(harness.addr(), method, target, &[header])
            .await
            .assert_json(413, too_large);
    }
    harness.finish().await;
}

#[tokio::test]
async fn oversized_targets_are_rejected() {
    let harness = Harness::start().await;
    let too_long = r#"{"error":"uri_too_long"}"#;

    let long_query = format!("/healthz?{}", "a".repeat(3000));
    support::get(harness.addr(), &long_query)
        .await
        .assert_json(414, too_long);
    let long_path = format!("/{}", "a".repeat(3000));
    support::get(harness.addr(), &long_path)
        .await
        .assert_json(414, too_long);

    // Exactly at the limit the request is routed normally.
    let at_limit = format!("/{}", "a".repeat(croffle_engine::http::MAX_URI_LEN - 1));
    support::get(harness.addr(), &at_limit)
        .await
        .assert_json(404, r#"{"error":"not_found"}"#);

    harness.finish().await;
}

#[tokio::test]
async fn malformed_requests_are_rejected() {
    let harness = Harness::start().await;

    let garbage = support::send_raw(harness.addr(), b"NOT AN HTTP REQUEST\r\n\r\n").await;
    assert_eq!(garbage.status, 400, "{garbage:?}");

    let bad_header = support::send_raw(
        harness.addr(),
        b"GET /healthz HTTP/1.1\r\nHost: localhost\r\nBad Header Name: x\r\n\r\n",
    )
    .await;
    assert_eq!(bad_header.status, 400, "{bad_header:?}");

    let many: Vec<String> = (0..croffle_engine::server::MAX_HEADERS + 1)
        .map(|i| format!("X-Filler-{i}: 1"))
        .collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let too_many = support::request(harness.addr(), "GET", "/healthz", &many).await;
    assert_eq!(too_many.status, 431, "{too_many:?}");

    harness.finish().await;
}

/// The AI routes admit only an active paired device, on the engine's own
/// origin, without a query, with the right method and a bounded JSON body;
/// everything else is refused before any handler work.
#[tokio::test]
async fn ai_routes_admit_only_active_devices() {
    let harness = Harness::start().await;
    let auth = Auth::new(harness.pool.clone());
    let pair = |kind| {
        let auth = auth.clone();
        async move {
            let token = auth.issue(kind).await.expect("issue a pairing token");
            auth.redeem(&token, kind, IpAddr::V4(Ipv4Addr::LOCALHOST))
                .await
                .expect("redeem the pairing token")
        }
    };
    let node = pair(Kind::Node).await;
    let revoked = pair(Kind::Device).await;
    auth.revoke(revoked.id).await.expect("revoke the device");
    let device = pair(Kind::Device).await;
    let bearer = |key: &str| format!("Authorization: Bearer {key}");
    let (node, revoked, device) = (bearer(&node.key), bearer(&revoked.key), bearer(&device.key));
    const JSON: &str = "Content-Type: application/json";
    let posts = [
        "/api/ai/accounts",
        "/api/ai/rename",
        "/api/ai/settings",
        "/api/ai/remove",
        "/api/ai/login",
        "/api/ai/cancel",
    ];
    let addr = harness.addr();

    support::request(addr, "GET", "/api/ai", &[])
        .await
        .assert_json(401, r#"{"error":"unauthorized"}"#);
    support::request(addr, "GET", "/api/ai", &[&revoked])
        .await
        .assert_json(401, r#"{"error":"unauthorized"}"#);
    support::request(addr, "GET", "/api/ai", &[&node])
        .await
        .assert_json(403, r#"{"error":"forbidden"}"#);
    support::request(addr, "GET", "/api/ai?x=1", &[&device])
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);
    support::request(
        addr,
        "GET",
        "/api/ai",
        &[&device, "Origin: https://attacker.example.com"],
    )
    .await
    .assert_json(403, r#"{"error":"forbidden"}"#);
    support::request_with_body(addr, "POST", "/api/ai", &[JSON, &device], "{}")
        .await
        .assert_json(413, r#"{"error":"payload_too_large"}"#);
    support::request(addr, "POST", "/api/ai", &[&device])
        .await
        .assert_json(405, r#"{"error":"method_not_allowed"}"#);

    let oversized = format!(r#"{{"label":"{}"}}"#, "a".repeat(1100));
    for path in posts {
        for key in [None, Some(&revoked)] {
            let mut headers = vec![JSON];
            headers.extend(key.map(String::as_str));
            support::request_with_body(addr, "POST", path, &headers, "{}")
                .await
                .assert_json(401, r#"{"error":"unauthorized"}"#);
        }
        support::request_with_body(addr, "POST", path, &[JSON, &node], "{}")
            .await
            .assert_json(403, r#"{"error":"forbidden"}"#);
        support::request_with_body(addr, "POST", &format!("{path}?x=1"), &[JSON, &device], "{}")
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
        support::request_with_body(
            addr,
            "POST",
            path,
            &[JSON, &device, "Origin: https://attacker.example.com"],
            "{}",
        )
        .await
        .assert_json(403, r#"{"error":"forbidden"}"#);
        support::request_with_body(addr, "POST", path, &[JSON, &device], &oversized)
            .await
            .assert_json(413, r#"{"error":"payload_too_large"}"#);
        support::request(addr, "GET", path, &[&device])
            .await
            .assert_json(405, r#"{"error":"method_not_allowed"}"#);
        support::request_with_body(addr, "POST", path, &[&device], "{}")
            .await
            .assert_json(415, r#"{"error":"unsupported_media_type"}"#);
    }
    harness.finish().await;
}

#[tokio::test]
async fn readiness_follows_database_availability() {
    let harness = Harness::start().await;
    support::get(harness.addr(), "/healthz")
        .await
        .assert_json(200, READY);
    healthcheck::check(harness.addr())
        .await
        .expect("healthcheck passes while the database is up");

    // Removing the database terminates the pool's sessions; reconnecting
    // then fails, so readiness must drop.
    harness.db.drop_database().await;
    let response = support::get(harness.addr(), "/healthz").await;
    response.assert_json(503, UNAVAILABLE);
    assert!(!response.body.contains(harness.db.name()));
    assert!(matches!(
        healthcheck::check(harness.addr()).await,
        Err(healthcheck::HealthcheckError::Status(503))
    ));

    harness.server.stop().await;
    harness.pool.close().await;
}

#[tokio::test]
async fn unreachable_database_is_reported_without_details() {
    let pool = db::connect_lazy(support::unreachable_options());
    let server = TestServer::start(pool.clone()).await;

    let response = tokio::time::timeout(
        Duration::from_secs(10),
        support::get(server.addr(), "/healthz"),
    )
    .await
    .expect("readiness answers within its time bound");
    response.assert_json(503, UNAVAILABLE);
    assert!(!response.body.contains(FAKE_PASSWORD));

    server.stop().await;
    pool.close().await;
}

#[tokio::test]
async fn startup_connection_to_an_unreachable_database_fails() {
    let failure = db::connect(support::unreachable_options())
        .await
        .expect_err("connecting to a missing socket must fail");
    assert!(!failure.to_string().contains(FAKE_PASSWORD), "{failure}");
}

/// Applies only migration 1 in isolation; later migrations are covered by
/// the tests of the modules that own them.
#[tokio::test]
async fn first_migration_creates_only_the_engine_schema() {
    let test_db = TestDb::create().await;
    let pool = test_db.pool().await;
    // A new schema grants PUBLIC nothing by default, which would hide a
    // missing REVOKE. Make new schemas public in this disposable database so
    // only the migration's REVOKE can satisfy `assert_migrated`.
    sqlx::raw_sql("ALTER DEFAULT PRIVILEGES GRANT ALL ON SCHEMAS TO PUBLIC")
        .execute(&pool)
        .await
        .expect("grant PUBLIC default schema privileges");

    let before = support::catalog_objects(&pool).await;
    db::migrator()
        .run_to(1, &pool)
        .await
        .expect("apply the first migration to a fresh database");
    let after = support::catalog_objects(&pool).await;

    let removed: Vec<&String> = before.difference(&after).collect();
    assert!(removed.is_empty(), "migration removed objects: {removed:?}");
    let added: BTreeSet<&str> = after.difference(&before).map(String::as_str).collect();
    let expected = BTreeSet::from([
        "schema croffle",
        // sqlx bookkeeping: the table, its primary key, row and array types.
        "relation public._sqlx_migrations r",
        "relation public._sqlx_migrations_pkey i",
        "type public._sqlx_migrations",
        "type public.__sqlx_migrations",
    ]);
    assert_eq!(added, expected, "objects created by migrating");
    support::assert_migrated_through(&pool, 1).await;

    // The remaining migrations apply on top of it.
    db::migrate(&pool)
        .await
        .expect("apply the later migrations");
    support::assert_migrated(&pool).await;

    pool.close().await;
    test_db.drop_database().await;
}

#[tokio::test]
async fn migrations_run_concurrently_and_idempotently() {
    let test_db = TestDb::create().await;
    let first = test_db.pool().await;
    let second = test_db.pool().await;

    // Two engines starting together, as in a rolling update.
    let (a, b) = tokio::join!(db::migrate(&first), db::migrate(&second));
    a.expect("first migrator succeeds");
    b.expect("second migrator succeeds");
    support::assert_migrated(&first).await;

    // Later restarts find everything applied and change nothing.
    let settled = support::catalog_objects(&first).await;
    for _ in 0..2 {
        db::migrate(&second).await.expect("re-running is a no-op");
    }
    support::assert_migrated(&first).await;
    assert_eq!(support::catalog_objects(&first).await, settled);

    first.close().await;
    second.close().await;
    test_db.drop_database().await;
}
