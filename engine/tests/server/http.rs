//! HTTP behavior of the engine against a real database.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use croffle_engine::auth::{Auth, Credentials, Kind};
use croffle_engine::db::PgPool;
use croffle_engine::events::Events;
use croffle_engine::{db, healthcheck};
use croffle_proto::v1;
use serde::Deserialize;
use serde_json::{Value, json};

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
async fn app_versions_exposes_only_mobile_minimums_before_pairing() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let path = "/api/app-versions";
    let response = support::get(addr, path).await;
    assert_eq!(response.status, 200, "{response:?}");
    assert_eq!(response.header("content-type"), Some("application/json"));
    response.assert_security_headers();

    let versions: Value = serde_json::from_str(&response.body).expect("mobile minimums");
    assert_eq!(versions.as_object().expect("version map").len(), 2);
    for platform in ["ios", "android"] {
        let version = versions[platform].as_str().expect("version string");
        let mut parts = version.split('.');
        for _ in 0..3 {
            let part = parts.next().expect("major.minor.patch");
            assert!(part == "0" || !part.starts_with('0'), "{version}");
            assert!(part.bytes().all(|byte| byte.is_ascii_digit()), "{version}");
            part.parse::<u64>().expect("version number");
        }
        assert_eq!(parts.next(), None);
    }

    support::request(addr, "POST", path, &[])
        .await
        .assert_json(405, r#"{"error":"method_not_allowed"}"#);
    support::get(addr, "/api/app-versions?verbose=1")
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);
    support::request(addr, "GET", path, &["Origin: https://other.example.com"])
        .await
        .assert_json(403, r#"{"error":"forbidden"}"#);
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
    let posts = [
        "/api/ai/accounts",
        "/api/ai/rename",
        "/api/ai/settings",
        "/api/ai/remove",
        "/api/ai/login",
        "/api/ai/cancel",
        "/api/ai/models",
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
    // A model order has a larger bound of its own, refused from the head
    // alone so the test never writes that much.
    let declared = format!(
        "Content-Length: {}",
        croffle_engine::http::MAX_AI_SETTINGS_BYTES + 1
    );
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
        let too_large = if path == "/api/ai/settings" {
            support::request(addr, "POST", path, &[JSON, &device, &declared]).await
        } else {
            support::request_with_body(addr, "POST", path, &[JSON, &device], &oversized).await
        };
        too_large.assert_json(413, r#"{"error":"payload_too_large"}"#);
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
        .run_to(1, pool.raw())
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

const HISTORY: &str = "/api/chat/history";
const JSON: &str = "Content-Type: application/json";
/// Most session events in one chat history page.
const HISTORY_PAGE: usize = 40;

/// Pairs a `kind` credential from documentation address `n`, so the
/// pairing limiter never interferes.
async fn paired(auth: &Auth, kind: Kind, n: u8) -> Credentials {
    let token = auth.issue(kind).await.expect("issue a pairing token");
    auth.redeem(&token, kind, IpAddr::V4(Ipv4Addr::new(192, 0, 2, n)))
        .await
        .expect("redeem the pairing token")
}

fn bearer(credentials: &Credentials) -> String {
    format!("Authorization: Bearer {}", credentials.key)
}

/// A bot named `name` with its session; returns both IDs.
async fn chat_session(pool: &PgPool, device: i64, name: &str) -> (i64, i64) {
    let bot: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.bots (name, created_by) VALUES ($1, $2) RETURNING id",
    )
    .bind(name)
    .bind(device)
    .fetch_one(pool)
    .await
    .expect("create a bot");
    let session =
        sqlx::query_scalar("INSERT INTO croffle.sessions (bot_id) VALUES ($1) RETURNING id")
            .bind(bot)
            .fetch_one(pool)
            .await
            .expect("create a session");
    (bot, session)
}

/// Stores `event` as a raw event row and returns it with its cursor and
/// stored time, as chat history answers it.
async fn store(pool: &PgPool, mut event: Value) -> Value {
    let id = |field: &str| event[field].as_i64().expect("an ID field");
    // An outcome of a tool call that names it, as the engine stores one.
    let call: i64 = if event["kind"] == "result" { 1 } else { 0 };
    let (cursor, created_at_ms, image_count, call_id, file_count): (i64, i64, i32, i64, i32) =
        sqlx::query_as(
            "INSERT INTO croffle.events \
             (actor_id, kind, bot_id, session_id, approval_id, text, call_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) \
         RETURNING cursor, created_at_ms, image_count, call_id, file_count",
        )
        .bind(id("actor_id"))
        .bind(event["kind"].as_str().expect("a kind"))
        .bind(id("bot_id"))
        .bind(id("session_id"))
        .bind(id("approval_id"))
        .bind(event["text"].as_str().expect("a text"))
        .bind(call)
        .fetch_one(pool)
        .await
        .expect("store an event");
    event["cursor"] = json!(cursor);
    event["created_at_ms"] = json!(created_at_ms);
    event["image_count"] = json!(image_count);
    event["call_id"] = json!(call_id);
    event["file_count"] = json!(file_count);
    event["reply_to"] = json!(0);
    event
}

/// An event as chat history answers it.
fn answered(event: &v1::Event) -> Value {
    json!({
        "cursor": event.cursor,
        "actor_id": event.actor_id,
        "kind": event.kind,
        "bot_id": event.bot_id,
        "session_id": event.session_id,
        "approval_id": event.approval_id,
        "text": event.text,
        "created_at_ms": event.created_at_ms,
        "image_count": event.image_count,
        "call_id": event.call_id,
        "file_count": event.file_count,
        "reply_to": event.reply_to,
    })
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Page {
    events: Vec<Value>,
    more: bool,
}

#[derive(Clone, Copy, Debug)]
enum Toward {
    Before(i64),
    After(i64),
}

impl Toward {
    fn body(self, session: i64) -> Value {
        match self {
            Self::Before(cursor) => json!({"session_id": session, "before": cursor}),
            Self::After(cursor) => json!({"session_id": session, "after": cursor}),
        }
    }

    /// The page the contract demands of a session holding `all`, oldest
    /// first: the at most [`HISTORY_PAGE`] events nearest the exclusive
    /// cursor, and whether more lie beyond them in that direction.
    fn expected(self, all: &[Value]) -> Page {
        let cursor = |event: &&Value| event["cursor"].as_i64().expect("a cursor");
        let (events, more) = match self {
            Self::Before(before) => {
                let older: Vec<&Value> = all.iter().filter(|e| cursor(e) < before).collect();
                let start = older.len().saturating_sub(HISTORY_PAGE);
                (older[start..].to_vec(), start > 0)
            }
            Self::After(after) => {
                let newer: Vec<&Value> = all.iter().filter(|e| cursor(e) > after).collect();
                let end = newer.len().min(HISTORY_PAGE);
                (newer[..end].to_vec(), newer.len() > end)
            }
        };
        Page {
            events: events.into_iter().cloned().collect(),
            more,
        }
    }
}

async fn history(addr: SocketAddr, key: &str, body: &Value) -> Page {
    let response =
        support::request_with_body(addr, "POST", HISTORY, &[JSON, key], &body.to_string()).await;
    assert_eq!(response.status, 200, "{body}: {response:?}");
    assert_eq!(
        response.header("content-type"),
        Some("application/json"),
        "{response:?}"
    );
    response.assert_security_headers();
    serde_json::from_str(&response.body).expect("a history page")
}

/// Chat history admits only an active paired device, on the engine's own
/// origin, without a query, with a bounded JSON body naming an existing
/// session and exactly one positive `before` or nonnegative `after`
/// cursor; credentials are checked before the body is read.
#[tokio::test]
async fn chat_history_admits_only_active_devices_and_strict_bodies() {
    const UNAUTHORIZED: &str = r#"{"error":"unauthorized"}"#;
    const FORBIDDEN: &str = r#"{"error":"forbidden"}"#;
    const INVALID: &str = r#"{"error":"invalid"}"#;
    let harness = Harness::start().await;
    let addr = harness.addr();
    let auth = Auth::new(harness.pool.clone());
    let node = bearer(&paired(&auth, Kind::Node, 1).await);
    let revoked = paired(&auth, Kind::Device, 2).await;
    auth.revoke(revoked.id).await.expect("revoke the device");
    let revoked = bearer(&revoked);
    let credentials = paired(&auth, Kind::Device, 3).await;
    let device = bearer(&credentials);
    let (_, session) = chat_session(&harness.pool, credentials.id, "a").await;
    let valid = json!({"session_id": session, "after": 0}).to_string();

    // A body that is not JSON shows the credential is checked first.
    for headers in [
        vec![JSON],
        vec![JSON, revoked.as_str()],
        vec![JSON, "Authorization: Bearer not-a-key"],
        vec![JSON, device.as_str(), device.as_str()],
    ] {
        support::request_with_body(addr, "POST", HISTORY, &headers, "not json")
            .await
            .assert_json(401, UNAUTHORIZED);
    }
    support::request_with_body(addr, "POST", HISTORY, &[JSON, &node], "not json")
        .await
        .assert_json(403, FORBIDDEN);
    support::request_with_body(
        addr,
        "POST",
        &format!("{HISTORY}?after=0"),
        &[JSON, &device],
        &valid,
    )
    .await
    .assert_json(400, INVALID);
    support::request_with_body(
        addr,
        "POST",
        HISTORY,
        &[JSON, &device, "Origin: https://attacker.example.com"],
        &valid,
    )
    .await
    .assert_json(403, FORBIDDEN);
    support::request(addr, "GET", HISTORY, &[&device])
        .await
        .assert_json(405, r#"{"error":"method_not_allowed"}"#);
    support::request_with_body(addr, "POST", HISTORY, &[&device], &valid)
        .await
        .assert_json(415, r#"{"error":"unsupported_media_type"}"#);
    let oversized = format!(
        r#"{{"session_id":{session},"after":0,"pad":"{}"}}"#,
        "a".repeat(croffle_engine::http::MAX_JSON_BYTES)
    );
    support::request_with_body(addr, "POST", HISTORY, &[JSON, &device], &oversized)
        .await
        .assert_json(413, r#"{"error":"payload_too_large"}"#);

    let unknown = session + 1000;
    for body in [
        "[1]".to_owned(),
        format!(r#"{{"session_id":{session}}}"#),
        format!(r#"{{"session_id":{session},"before":5,"after":1}}"#),
        format!(r#"{{"session_id":{session},"before":null}}"#),
        r#"{"session_id":0,"after":0}"#.to_owned(),
        format!(r#"{{"session_id":{session},"before":0}}"#),
        format!(r#"{{"session_id":{session},"after":-1}}"#),
        format!(r#"{{"session_id":"{session}","after":0}}"#),
        format!(r#"{{"session_id":{session},"after":1.5}}"#),
        format!(r#"{{"session_id":{session},"before":9223372036854775808}}"#),
        format!(r#"{{"session_id":{session},"after":0,"limit":10}}"#),
        format!(r#"{{"session_id":{session},"after":0,"after":0}}"#),
        format!("{valid}{{}}"),
        format!(r#"{{"session_id":{unknown},"after":0}}"#),
    ] {
        support::request_with_body(addr, "POST", HISTORY, &[JSON, &device], &body)
            .await
            .assert_json(400, INVALID);
    }

    // A session without events answers an exhausted empty page each way.
    let empty = Page {
        events: Vec::new(),
        more: false,
    };
    for toward in [Toward::Before(i64::MAX), Toward::After(0)] {
        assert_eq!(history(addr, &device, &toward.body(session)).await, empty);
    }
    // Revocation takes effect on the next request.
    auth.revoke(credentials.id)
        .await
        .expect("revoke the device");
    support::request_with_body(addr, "POST", HISTORY, &[JSON, &device], &valid)
        .await
        .assert_json(401, UNAUTHORIZED);
    harness.finish().await;
}

/// Chat history pages one session's raw event rows, turn markers and
/// approvals included, oldest first in both directions: each page holds the
/// at most 40 events nearest its exclusive cursor, which may fall on a gap or
/// on another session's or a global event; consecutive pages meet without a
/// gap or an overlap, and `more` is false exactly when that direction is
/// exhausted.
#[tokio::test]
async fn chat_history_pages_one_session_each_way_without_gaps_or_overlap() {
    const KINDS: [&str; 5] = [
        "user",
        "ai_started",
        "ai_delta",
        "ai_done",
        "approval_requested",
    ];
    let harness = Harness::start().await;
    let addr = harness.addr();
    let pool = &harness.pool;
    let auth = Auth::new(pool.clone());
    let device = paired(&auth, Kind::Device, 1).await;
    let other = paired(&auth, Kind::Device, 2).await;
    let key = bearer(&device);
    let (bot_a, a) = chat_session(pool, device.id, "a").await;
    let (bot_b, b) = chat_session(pool, device.id, "b").await;
    let row = |actor: i64, kind: &str, bot: i64, session: i64, approval: usize, text: String| {
        json!({
            "actor_id": actor,
            "kind": kind,
            "bot_id": bot,
            "session_id": session,
            "approval_id": approval,
            "text": text,
        })
    };

    // 81 events of A, interleaved with B's, a global event, and the gap a
    // rolled-back writer leaves.
    let (mut in_a, mut in_b, mut global, mut gap) = (Vec::new(), Vec::new(), 0, 0);
    for i in 0..81_usize {
        let kind = KINDS[i % KINDS.len()];
        let actor = if i % 4 == 0 { other.id } else { device.id };
        let approval = if kind == "approval_requested" {
            i + 1
        } else {
            0
        };
        let text = format!("a{i} \"quoted\" \\ ✓\n");
        in_a.push(store(pool, row(actor, kind, bot_a, a, approval, text)).await);
        if i % 4 == 0 {
            let text = format!("b{i}");
            in_b.push(store(pool, row(device.id, "user", bot_b, b, 0, text)).await);
        }
        if i == 10 {
            let event = row(device.id, "bot_created", bot_a, 0, 0, String::new());
            global = store(pool, event).await["cursor"]
                .as_i64()
                .expect("a cursor");
        }
        if i == 20 {
            let mut tx = pool.begin().await.expect("begin");
            gap = sqlx::query_scalar(
                "INSERT INTO croffle.events (actor_id, kind, bot_id, session_id, approval_id, text) \
                 VALUES ($1, 'user', $2, $3, 0, 'lost') RETURNING cursor",
            )
            .bind(device.id)
            .bind(bot_a)
            .bind(a)
            .fetch_one(&mut *tx)
            .await
            .expect("store an event that is rolled back");
            tx.rollback().await.expect("roll back");
        }
    }
    let at = |i: usize| in_a[i]["cursor"].as_i64().expect("a cursor");

    // Walking either way joins the pages into exactly the session.
    let (mut pages, mut before) = (Vec::new(), i64::MAX);
    while pages.len() < 4 {
        let page = history(addr, &key, &Toward::Before(before).body(a)).await;
        before = page
            .events
            .first()
            .map_or(0, |e| e["cursor"].as_i64().expect("a cursor"));
        pages.insert(0, page.events);
        if !page.more {
            break;
        }
    }
    assert_eq!(pages.iter().map(Vec::len).collect::<Vec<_>>(), [1, 40, 40]);
    assert_eq!(pages.concat(), in_a);
    let (mut pages, mut after) = (Vec::new(), 0);
    while pages.len() < 4 {
        let page = history(addr, &key, &Toward::After(after).body(a)).await;
        after = page
            .events
            .last()
            .map_or(0, |e| e["cursor"].as_i64().expect("a cursor"));
        pages.push(page.events);
        if !page.more {
            break;
        }
    }
    assert_eq!(pages.iter().map(Vec::len).collect::<Vec<_>>(), [40, 40, 1]);
    assert_eq!(pages.concat(), in_a);

    // Endpoints, exactly 40 versus 41 beyond the cursor, and cursors that
    // are not the session's.
    let foreign = in_b[10]["cursor"].as_i64().expect("a cursor");
    for toward in [
        Toward::Before(at(0)),
        Toward::Before(at(40)),
        Toward::Before(at(41)),
        Toward::After(at(39)),
        Toward::After(at(40)),
        Toward::After(at(80)),
        Toward::Before(gap),
        Toward::After(gap),
        Toward::Before(foreign),
        Toward::After(foreign),
        Toward::Before(global),
        Toward::After(global),
    ] {
        assert_eq!(
            history(addr, &key, &toward.body(a)).await,
            toward.expected(&in_a),
            "{toward:?}"
        );
    }
    assert_eq!(
        history(addr, &key, &Toward::Before(i64::MAX).body(b)).await,
        Page {
            events: in_b,
            more: false
        }
    );

    // The live tail is exhausted until the session grows.
    let tail = Toward::After(at(80)).body(a);
    let newest = store(
        pool,
        row(other.id, "ai_started", bot_a, a, 0, String::new()),
    )
    .await;
    assert_eq!(
        history(addr, &key, &tail).await,
        Page {
            events: vec![newest],
            more: false
        }
    );
    harness.finish().await;
}

/// Obviously fake key of a device paired before events kept their time.
const LEGACY_KEY: &str = "2222222222222222222222222222222222222222222222222222222222222222";
/// Last migration before events recorded when they were stored.
const BEFORE_EVENT_TIMES: i64 = 26;

/// Chat history answers each event's stored time and image count exactly as
/// the replay does: the database clock at the append, whatever the caller
/// claimed, and 0 (unknown) for an event stored before the log kept times.
#[tokio::test]
async fn chat_history_and_replay_agree_on_when_each_event_was_stored() {
    let test_db = TestDb::create().await;
    let pool = test_db.pool().await;
    db::migrator()
        .run_to(BEFORE_EVENT_TIMES, pool.raw())
        .await
        .expect("migrate to before event times");
    let device: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.devices (kind, key_hash) \
         VALUES ('device', sha256(decode($1, 'hex'))) RETURNING id",
    )
    .bind(LEGACY_KEY)
    .fetch_one(&pool)
    .await
    .expect("insert a legacy device");
    let (bot, session) = chat_session(&pool, device, "a").await;
    let legacy: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.events (actor_id, kind, bot_id, session_id, approval_id, text) \
         VALUES ($1, 'user', $2, $3, 0, 'before the upgrade') RETURNING cursor",
    )
    .bind(device)
    .bind(bot)
    .bind(session)
    .fetch_one(&pool)
    .await
    .expect("insert a legacy event");
    db::migrate(&pool).await.expect("upgrade the database");
    support::assert_migrated(&pool).await;
    let server = TestServer::start(pool.clone()).await;
    let harness = Harness {
        db: test_db,
        pool,
        server,
    };

    let events = Events::new(harness.pool.clone());
    let start = support::database_millis(&harness.pool).await;
    let mut appended = Vec::new();
    for (kind, claimed, image_count) in [
        ("user", 1, 6),
        ("assistant_images", 2, 1),
        ("assistant", i64::MAX, 0),
    ] {
        let event = v1::Event {
            kind: kind.to_owned(),
            bot_id: bot,
            session_id: session,
            text: format!("{kind} after the upgrade"),
            created_at_ms: claimed,
            image_count,
            ..v1::Event::default()
        };
        appended.push(events.append(device, event).await.expect("append"));
    }
    let end = support::database_millis(&harness.pool).await;
    for event in &appended {
        assert!(
            (start..=end).contains(&event.created_at_ms),
            "{start}..={end}: {event:?}"
        );
    }

    let replayed = events.page(0).await.expect("replay");
    assert_eq!(replayed.len(), 4, "{replayed:?}");
    assert_eq!((replayed[0].cursor, replayed[0].created_at_ms), (legacy, 0));
    assert_eq!(
        replayed
            .iter()
            .map(|event| event.image_count)
            .collect::<Vec<_>>(),
        [0, 6, 1, 0]
    );
    assert_eq!(&replayed[1..], appended.as_slice());
    let expected = Page {
        events: replayed.iter().map(answered).collect(),
        more: false,
    };
    let key = format!("Authorization: Bearer {LEGACY_KEY}");
    for toward in [Toward::Before(i64::MAX), Toward::After(0)] {
        assert_eq!(
            history(harness.addr(), &key, &toward.body(session)).await,
            expected,
            "{toward:?}"
        );
    }
    harness.finish().await;
}
