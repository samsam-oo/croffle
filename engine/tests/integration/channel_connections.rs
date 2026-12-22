//! Managed channel connections over `GET`/`POST /api/channels` and signed
//! deliveries to `POST /hooks/{id}`: only active paired devices of the
//! engine's own origin read, change, or preview them; secrets are taken only
//! over HTTPS or loopback and never answered or stored in PostgreSQL; a
//! change or preview needs the current revision; a preview decides by the
//! stored rules and leaves nothing behind. Saving seals secrets under the
//! engine's keys, which are set up once per process from its AI home, so
//! that test runs itself again as a child process with a home of its own.

use std::os::unix::fs::PermissionsExt as _;
use std::time::Duration;

use aws_lc_rs::hmac;
use croffle_engine::auth::Kind;
use croffle_engine::{ai, secrets};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::mcp::{bot, pair};
use crate::support::{self, Harness, RawResponse};

const CHANNELS: &str = "/api/channels";
const JSON: &str = "Content-Type: application/json";
/// Most bytes of a `POST /api/channels` body.
const MAX_BODY: usize = 128 * 1024;
/// Set only for the child process.
const CHILD: &str = "CROFFLE_TEST_CHANNEL_CONNECTIONS";
/// Longest run of the child process.
const CHILD_WAIT: Duration = Duration::from_secs(120);
const ROOM: &str = "1000000000000000001";
const QUIET_ROOM: &str = "1000000000000000002";
const USER: &str = "2000000000000000001";

fn bearer(key: &str) -> String {
    format!("Authorization: Bearer {key}")
}

async fn list(harness: &Harness, key: &str) -> Value {
    let auth = bearer(key);
    parsed(&support::request(harness.addr(), "GET", CHANNELS, &[&auth]).await)
}

async fn post(harness: &Harness, key: &str, body: &Value) -> RawResponse {
    let auth = bearer(key);
    let body = body.to_string();
    support::request_with_body(harness.addr(), "POST", CHANNELS, &[JSON, &auth], &body).await
}

fn parsed(response: &RawResponse) -> Value {
    assert_eq!(response.status, 200, "{response:?}");
    response.assert_security_headers();
    serde_json::from_str(&response.body).expect("JSON body")
}

fn refused(response: &RawResponse, status: u16, code: &str) {
    response.assert_json(status, &json!({ "error": code }).to_string());
}

async fn count(pool: &PgPool, table: &'static str) -> i64 {
    sqlx::query_scalar(match table {
        "events" => "SELECT count(*) FROM croffle.events",
        "inbox" => "SELECT count(*) FROM croffle.channel_inbox",
        "connections" => "SELECT count(*) FROM croffle.channel_connections",
        other => panic!("unknown table {other}"),
    })
    .fetch_one(pool)
    .await
    .expect("count rows")
}

fn hook(owner: i64, name: &str) -> Value {
    json!({ "name": name, "provider": "incoming", "owner": owner, "enabled": true })
}

#[tokio::test]
async fn only_devices_of_the_engines_origin_reach_the_connections() {
    let harness = Harness::start().await;
    let (device, key) = pair(&harness, Kind::Device).await;
    let (_, node) = pair(&harness, Kind::Node).await;
    let owner = bot(&harness.pool, device, "owner").await;
    let events = count(&harness.pool, "events").await;
    let auth = bearer(&key);

    let overview = list(&harness, &key).await;
    assert_eq!(overview["connections"], json!([]));
    assert_eq!(overview["secure"], true, "loopback");

    let save = json!({
        "op": "save", "config": hook(owner, "Deploys"), "secrets": { "token": "k".repeat(40) },
    });
    let body = save.to_string();
    for method in ["GET", "POST"] {
        let send = async |headers: &[&str], target: &str| {
            let body = if method == "GET" { "" } else { body.as_str() };
            support::request_with_body(harness.addr(), method, target, headers, body).await
        };
        refused(&send(&[JSON], CHANNELS).await, 401, "unauthorized");
        let unknown = bearer(&"0".repeat(64));
        refused(
            &send(&[JSON, &unknown], CHANNELS).await,
            401,
            "unauthorized",
        );
        let node = bearer(&node);
        refused(&send(&[JSON, &node], CHANNELS).await, 403, "forbidden");
        let foreign = [JSON, &auth, "Origin: http://evil.example.com"];
        refused(&send(&foreign, CHANNELS).await, 403, "forbidden");
        let query = format!("{CHANNELS}?a=1");
        refused(&send(&[JSON, &auth], &query).await, 400, "invalid");
    }

    // Plain HTTP to another host than loopback: readable, but no secrets.
    let lan = format!("Host: engine.example.com\r\nConnection: close\r\n{auth}\r\n");
    let read = format!("GET {CHANNELS} HTTP/1.1\r\n{lan}\r\n");
    let overview = parsed(&support::send_raw(harness.addr(), read.as_bytes()).await);
    assert_eq!(overview["secure"], false);
    let write = format!(
        "POST {CHANNELS} HTTP/1.1\r\n{lan}{JSON}\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let response = support::send_raw(harness.addr(), write.as_bytes()).await;
    refused(&response, 403, "forbidden");

    let mut unknown_field = save.clone();
    unknown_field["config"]["everyone"] = json!(true);
    let mut unknown_secret = save.clone();
    unknown_secret["secrets"]["password"] = json!("x");
    let id = "0".repeat(32);
    for body in [
        json!({}),
        json!({ "op": "send" }),
        json!({ "op": "save" }),
        json!({ "op": "save", "config": hook(owner, "Deploys") }),
        json!({ "op": "save", "id": id, "config": hook(owner, "Deploys") }),
        json!({ "op": "remove", "id": id }),
        json!({ "op": "test", "id": id, "revision": 1 }),
        json!({ "op": "test", "id": id, "revision": 1, "message": { "admin": true } }),
        unknown_field,
        unknown_secret,
    ] {
        let response = post(&harness, &key, &body).await;
        assert_eq!(response.status, 400, "{body}: {response:?}");
    }
    // Refused by its declared length, before any of it is read.
    let long = format!(
        "POST {CHANNELS} HTTP/1.1\r\n{lan}{JSON}\r\nContent-Length: {}\r\n\r\n",
        MAX_BODY + 1
    );
    let response = support::send_raw(harness.addr(), long.as_bytes()).await;
    refused(&response, 413, "payload_too_large");

    assert_eq!(count(&harness.pool, "connections").await, 0);
    assert_eq!(count(&harness.pool, "events").await, events);
    harness.finish().await;
}

/// Stored directly: saving a Discord connection would ask Discord who its
/// bot is.
async fn store_discord(pool: &PgPool, sponsor: i64, owner: i64) -> String {
    let id = "ab".repeat(16);
    let rules = |receive_only: bool| json!({ "receive_only": receive_only, "mention": true });
    sqlx::query(
        "INSERT INTO croffle.channel_connections (id, sponsor, identity, generation, config) \
         VALUES ($1, $2, '3000000000000000001', $3, $4)",
    )
    .bind(&id)
    .bind(sponsor)
    .bind("cd".repeat(32))
    .bind(json!({
        "name": "Home", "provider": "discord", "owner": owner, "enabled": true,
        "rooms": [ROOM, QUIET_ROOM], "users": [USER], "rules": rules(false),
        "overrides": { QUIET_ROOM: rules(true) },
    }))
    .execute(pool)
    .await
    .expect("store a connection");
    id
}

#[tokio::test]
async fn a_preview_applies_the_current_rules_and_leaves_nothing_behind() {
    let harness = Harness::start().await;
    let pool = harness.pool.clone();
    let (device, key) = pair(&harness, Kind::Device).await;
    let owner = bot(&pool, device, "owner").await;
    let id = store_discord(&pool, device, owner).await;
    let events = count(&pool, "events").await;

    let message = |room: &str, sender: &str, mentioned: bool| {
        json!({
            "id": "4000000000000000001", "room": room, "thread": null, "sender": sender,
            "roles": [], "text": "hello", "dm": false, "mentioned": mentioned,
            "replied": false, "other_mention": false,
        })
    };
    let test = |revision: i64, message: Value| json!({ "op": "test", "id": id, "revision": revision, "message": message });
    let action = async |message: Value| {
        parsed(&post(&harness, &key, &test(1, message)).await)["action"].clone()
    };
    assert_eq!(action(message(ROOM, USER, true)).await, "respond");
    for (reason, ignored) in [
        ("no trigger", message(ROOM, USER, false)),
        ("receive only here", message(QUIET_ROOM, USER, true)),
        ("a stranger", message(ROOM, "2000000000000000002", true)),
        ("another room", message("1000000000000000003", USER, true)),
    ] {
        assert_ne!(action(ignored).await, "respond", "{reason}");
    }
    assert_eq!(count(&pool, "inbox").await, 0);
    assert_eq!(count(&pool, "events").await, events);

    let mentioned = message(ROOM, USER, true);
    let stale = post(&harness, &key, &test(2, mentioned.clone())).await;
    refused(&stale, 409, "conflict");
    sqlx::query(
        "UPDATE croffle.channel_connections \
         SET config = jsonb_set(config, '{enabled}', 'false'), revision = 2",
    )
    .execute(&pool)
    .await
    .expect("disable the connection");
    let disabled = post(&harness, &key, &test(2, mentioned)).await;
    refused(&disabled, 403, "forbidden");
    harness.finish().await;
}

/// Posts `body` to hook `id` as delivery `delivery`, signed with `secret`.
async fn deliver(
    harness: &Harness,
    id: &str,
    secret: &str,
    delivery: &str,
    extra: &[&str],
) -> RawResponse {
    let body = r#"{"action":"deployed"}"#;
    let tag = hmac::sign(
        &hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes()),
        body.as_bytes(),
    );
    let signature = format!("X-Hub-Signature-256: sha256={}", hex::encode(tag));
    let delivery = format!("X-Delivery-Id: {delivery}");
    let mut headers = vec![JSON, &signature, &delivery];
    headers.extend(extra);
    let target = format!("/hooks/{id}");
    support::request_with_body(harness.addr(), "POST", &target, &headers, body).await
}

async fn hooks_are_saved_and_delivered_to() {
    let harness = Harness::start().await;
    let pool = harness.pool.clone();
    secrets::initialize(&pool).await.expect("engine keys");
    let (device, key) = pair(&harness, Kind::Device).await;
    let owner = bot(&pool, device, "owner").await;
    // Obviously fake, and long enough for a signing secret.
    let secret = "not-a-real-signing-secret-".repeat(2);

    let save = json!({
        "op": "save", "config": hook(owner, "Deploys"), "secrets": { "token": secret },
    });
    let response = post(&harness, &key, &save).await;
    assert!(!response.body.contains(&secret), "{response:?}");
    let overview = parsed(&response);
    assert_eq!(overview["enabled"], true);
    let stored = &overview["connections"][0];
    assert_eq!(
        (&stored["revision"], &stored["sponsor"], &stored["identity"]),
        (&json!(1), &json!(device), &json!(""))
    );
    assert_eq!(stored["config"]["name"], "Deploys");
    assert!(stored["status"].is_string(), "{stored}");
    assert!(stored.get("generation").is_none(), "{stored}");
    let id = stored["id"].as_str().expect("connection ID").to_owned();
    let row: String =
        sqlx::query_scalar("SELECT to_jsonb(c)::text FROM croffle.channel_connections c")
            .fetch_one(&pool)
            .await
            .expect("read the row");
    assert!(!row.contains(&secret), "{row}");

    // An edit without secrets keeps them; a stale one changes nothing.
    let edit = |revision: i64, name: &str| json!({ "op": "save", "id": id, "revision": revision, "config": hook(owner, name) });
    let edited = parsed(&post(&harness, &key, &edit(1, "Releases")).await);
    assert_eq!(edited["connections"][0]["revision"], 2);
    refused(
        &post(&harness, &key, &edit(1, "Late")).await,
        409,
        "conflict",
    );
    let listed = list(&harness, &key).await;
    assert_eq!(listed["connections"][0]["config"]["name"], "Releases");

    let accepted = |response: &RawResponse| assert_eq!(response.status, 202, "{response:?}");
    let wrong = "another-fake-signing-secret-".repeat(2);
    let forged = deliver(&harness, &id, &wrong, "d-1", &[]).await;
    refused(&forged, 401, "unauthorized");
    let browser = ["Origin: http://localhost"];
    let from_page = deliver(&harness, &id, &secret, "d-1", &browser).await;
    refused(&from_page, 403, "forbidden");
    let query = deliver(&harness, &format!("{id}?a=1"), &secret, "d-1", &[]).await;
    refused(&query, 400, "invalid");
    assert_eq!(count(&pool, "inbox").await, 0);
    accepted(&deliver(&harness, &id, &secret, "d-1", &[]).await);
    accepted(&deliver(&harness, &id, &secret, "d-1", &[]).await);
    // The signature does not cover the ID, so a replay may carry another.
    accepted(&deliver(&harness, &id, &secret, "d-2", &[]).await);
    assert_eq!(count(&pool, "inbox").await, 1);

    let remove = |revision: i64| json!({ "op": "remove", "id": id, "revision": revision });
    refused(&post(&harness, &key, &remove(1)).await, 409, "conflict");
    let removed = parsed(&post(&harness, &key, &remove(2)).await);
    assert_eq!(removed["connections"], json!([]));
    let gone = deliver(&harness, &id, &secret, "d-3", &[]).await;
    refused(&gone, 401, "unauthorized");
    harness.finish().await;
}

#[tokio::test]
async fn webhooks_keep_their_secret_and_take_only_signed_deliveries() {
    if std::env::var_os(CHILD).is_some() {
        return hooks_are_saved_and_delivered_to().await;
    }
    let place = tempfile::tempdir().expect("temporary directory");
    std::fs::set_permissions(place.path(), std::fs::Permissions::from_mode(0o700))
        .expect("private directory");
    let (_, module) = module_path!().split_once("::").expect("crate prefix");
    let test = format!("{module}::webhooks_keep_their_secret_and_take_only_signed_deliveries");
    let mut command = tokio::process::Command::new(std::env::current_exe().expect("test binary"));
    command
        .args([test.as_str(), "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, "1")
        .env(ai::HOME, place.path().join("ai"))
        .env_remove(secrets::KEY_VAR)
        .kill_on_drop(true);
    let output = tokio::time::timeout(CHILD_WAIT, command.output())
        .await
        .expect("child test ends in time")
        .expect("run child test");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && stdout.contains("test result: ok. 1 passed"),
        "child test failed:\n{stdout}\n{stderr}"
    );
}
