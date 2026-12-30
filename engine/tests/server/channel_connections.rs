//! Managed channel connections over `GET`/`POST /api/channels` and signed
//! deliveries to `POST /hooks/{id}`: only active paired devices of the
//! engine's own origin read, change, or preview them; secrets are taken over
//! plain HTTP too, on loopback and other hosts, and never answered, logged,
//! or stored in PostgreSQL; a change or preview needs the current revision;
//! a preview decides by the stored rules and leaves nothing behind; another
//! bot takes a connection over without its secrets being entered. Saving new
//! ones seals them under the engine's keys, which are set up once per process
//! from its AI home, so the tests that save run themselves again as a child
//! process with a home of its own ([`isolated`]).

use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use aws_lc_rs::hmac;
use croffle_engine::auth::Kind;
use croffle_engine::db::PgPool;
use croffle_engine::{ai, db, secrets};
use serde_json::{Value, json};

use crate::support::mcp::{bot, pair};
use crate::support::{self, Harness, RawResponse, TestDb};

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
/// `Host` of an engine reached over plain HTTP on another host than
/// loopback, and the origin of its app there.
const LAN: &str = "engine.example.com:8080";
const LAN_ORIGIN: &str = "http://engine.example.com:8080";
/// Obviously fake; repeated by [`token`] to the length of a signing secret.
const SECRET: &str = "not-a-real-signing-secret-";
const OTHER_SECRET: &str = "another-fake-signing-secret-";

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

/// `GET`, or `POST` with `body`, to the engine at [`LAN`], as a page of
/// `origin` sends it.
async fn page(harness: &Harness, key: &str, origin: &str, body: Option<&Value>) -> RawResponse {
    let method = if body.is_some() { "POST" } else { "GET" };
    let body = body.map(Value::to_string).unwrap_or_default();
    let auth = bearer(key);
    let request = format!(
        "{method} {CHANNELS} HTTP/1.1\r\nHost: {LAN}\r\nConnection: close\r\n\
         Origin: {origin}\r\n{auth}\r\n{JSON}\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    support::send_raw(harness.addr(), request.as_bytes()).await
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

fn token(secret: &str) -> String {
    secret.repeat(2)
}

#[tokio::test]
async fn only_devices_of_the_engines_origin_reach_the_connections() {
    let harness = Harness::start().await;
    let (device, key) = pair(&harness, Kind::Device).await;
    let (_, node) = pair(&harness, Kind::Node).await;
    let owner = bot(&harness.pool, device, "owner").await;
    let events = count(&harness.pool, "events").await;
    let auth = bearer(&key);

    // This process never set up the engine's keys.
    let empty = json!({ "enabled": false, "connections": [] });
    assert_eq!(list(&harness, &key).await, empty);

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

    // Another host than loopback answers the same; without the engine's
    // keys, no secret is taken on either.
    let overview = page(&harness, &key, LAN_ORIGIN, None).await;
    assert_eq!(parsed(&overview), empty);
    for response in [
        post(&harness, &key, &save).await,
        page(&harness, &key, LAN_ORIGIN, Some(&save)).await,
    ] {
        refused(&response, 503, "unavailable");
    }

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
        "POST {CHANNELS} HTTP/1.1\r\nHost: {LAN}\r\nConnection: close\r\n{auth}\r\n{JSON}\r\n\
         Content-Length: {}\r\n\r\n",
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

#[tokio::test]
async fn another_bot_takes_over_a_chat_connection_without_its_token() {
    let harness = Harness::start().await;
    let pool = harness.pool.clone();
    let (device, key) = pair(&harness, Kind::Device).await;
    let (_, node) = pair(&harness, Kind::Node).await;
    let owner = bot(&pool, device, "owner").await;
    let next = bot(&pool, device, "next").await;
    let id = store_discord(&pool, device, owner).await;
    let private = |config: &Value| {
        [&config["rules"], &config["overrides"][QUIET_ROOM]].map(|rules| {
            ["memory", "user_profile", "platform_history", "app_tools"]
                .map(|field| rules[field].clone())
        })
    };
    let save = |revision: i64, config: &Value| json!({ "op": "save", "id": id, "revision": revision, "config": config });

    let mut config = list(&harness, &key).await["connections"][0]["config"].clone();
    let off = [json!(false), json!(false), json!(false), json!(false)];
    assert_eq!(private(&config), [off.clone(), off.clone()], "by default");
    config["rules"]["memory"] = json!(true);
    config["rules"]["platform_history"] = json!(true);
    config["rules"]["app_tools"] = json!(true);
    config["overrides"][QUIET_ROOM]["user_profile"] = json!(true);
    config["overrides"][QUIET_ROOM]["app_tools"] = json!(true);
    config["overrides"][QUIET_ROOM]["memory_scope"] = json!("selected");
    config["overrides"][QUIET_ROOM]["memory_users"] = json!([USER]);
    config["grants"] = json!([
        { "bot": owner, "send": true, "react": false, "history": true },
    ]);
    let saved = parsed(&post(&harness, &key, &save(1, &config)).await);
    assert_eq!(saved["connections"][0]["config"], config, "each on its own");

    let mut moved = config.clone();
    moved["owner"] = json!(next);
    let mut unknown = config.clone();
    unknown["owner"] = json!(next + 1);
    refused(
        &post(&harness, &node, &save(2, &moved)).await,
        403,
        "forbidden",
    );
    refused(
        &post(&harness, &key, &save(1, &moved)).await,
        409,
        "conflict",
    );
    refused(
        &post(&harness, &key, &save(2, &unknown)).await,
        400,
        "invalid",
    );
    assert_eq!(
        list(&harness, &key).await["connections"][0]["config"],
        config
    );

    let answer = parsed(&post(&harness, &key, &save(2, &moved)).await);
    let stored = &answer["connections"][0];
    // Notes stay on or off as set, with whom they are for; only the
    // platform's history goes off.
    moved["rules"]["platform_history"] = json!(false);
    assert_eq!(stored["config"], moved);
    assert_eq!(
        (&stored["id"], &stored["revision"], &stored["identity"]),
        (&json!(id), &json!(3), &json!("3000000000000000001"))
    );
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
    let secret = token(SECRET);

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
    let wrong = token(OTHER_SECRET);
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

async fn hooks_change_their_bot_and_keep_their_secret() {
    let harness = Harness::start().await;
    let pool = harness.pool.clone();
    secrets::initialize(&pool).await.expect("engine keys");
    let (device, key) = pair(&harness, Kind::Device).await;
    let owner = bot(&pool, device, "owner").await;
    let next = bot(&pool, device, "next").await;
    let secret = token(SECRET);
    let add = json!({
        "op": "save", "config": hook(owner, "Deploys"), "secrets": { "token": secret },
    });
    let added = parsed(&post(&harness, &key, &add).await);
    let id = added["connections"][0]["id"]
        .as_str()
        .expect("connection ID")
        .to_owned();
    let delivered = deliver(&harness, &id, &secret, "d-1", &[]).await;
    assert_eq!(delivered.status, 202, "{delivered:?}");
    let waiting = async || -> Vec<bool> {
        sqlx::query_scalar("SELECT message IS NOT NULL FROM croffle.channel_inbox")
            .fetch_all(&pool)
            .await
            .expect("read the inbox")
    };
    assert_eq!(waiting().await, [true]);

    let save = |config: Value| json!({ "op": "save", "id": id, "revision": 1, "config": config });
    let mut private = hook(next, "Deploys");
    private["rules"] = json!({ "memory": true });
    let response = post(&harness, &key, &save(private)).await;
    refused(&response, 400, "invalid");
    let moved = parsed(&post(&harness, &key, &save(hook(next, "Deploys"))).await);
    let stored = &moved["connections"][0];
    assert_eq!(
        (&stored["id"], &stored["revision"]),
        (&json!(id), &json!(2))
    );
    assert_eq!(stored["config"]["owner"], next);
    assert_eq!(stored["config"]["grants"], json!([]));

    // The event that waited is not for the next bot, and with the kept
    // secret it is still known when it comes again.
    assert_eq!(waiting().await, [false]);
    let again = deliver(&harness, &id, &secret, "d-2", &[]).await;
    assert_eq!(again.status, 202, "{again:?}");
    assert_eq!(waiting().await, [false]);

    // An outgoing webhook stays with its bot.
    let mut outgoing = hook(owner, "Out");
    outgoing["provider"] = json!("outgoing");
    let add = json!({
        "op": "save", "config": outgoing,
        "secrets": { "token": "https://hooks.example.com/run" },
    });
    let added = parsed(&post(&harness, &key, &add).await);
    let id = added["connections"][1]["id"].clone();
    outgoing["owner"] = json!(next);
    let save = json!({ "op": "save", "id": id, "revision": 1, "config": outgoing });
    refused(&post(&harness, &key, &save).await, 409, "conflict");
    harness.finish().await;
}

async fn secrets_are_saved_and_replaced_over_plain_http() {
    let harness = Harness::start().await;
    let pool = harness.pool.clone();
    secrets::initialize(&pool).await.expect("engine keys");
    let (device, key) = pair(&harness, Kind::Device).await;
    let (_, node) = pair(&harness, Kind::Node).await;
    let owner = bot(&pool, device, "owner").await;
    let (first, second) = (token(SECRET), token(OTHER_SECRET));
    let save = json!({
        "op": "save", "config": hook(owner, "Deploys"), "secrets": { "token": first },
    });

    let overview = page(&harness, &key, LAN_ORIGIN, None).await;
    let empty = json!({ "enabled": true, "connections": [] });
    assert_eq!(parsed(&overview), empty);

    // Still only a paired device, and only from the engine's own page.
    let unknown = "0".repeat(64);
    let other_scheme = LAN_ORIGIN.replacen("http:", "https:", 1);
    for (key, origin, status, code) in [
        (&unknown, LAN_ORIGIN, 401, "unauthorized"),
        (&node, LAN_ORIGIN, 403, "forbidden"),
        (&key, "http://evil.example.com", 403, "forbidden"),
        (&key, other_scheme.as_str(), 403, "forbidden"),
    ] {
        let response = page(&harness, key, origin, Some(&save)).await;
        refused(&response, status, code);
    }
    assert_eq!(count(&pool, "connections").await, 0);

    let added = page(&harness, &key, LAN_ORIGIN, Some(&save)).await;
    let stored = parsed(&added)["connections"][0].clone();
    assert_eq!(stored["revision"], 1);
    let id = stored["id"].as_str().expect("connection ID").to_owned();
    let delivered = deliver(&harness, &id, &first, "d-1", &[]).await;
    assert_eq!(delivered.status, 202, "{delivered:?}");

    let mut replace = save;
    replace["id"] = json!(id);
    replace["revision"] = json!(1);
    replace["secrets"]["token"] = json!(second);
    let replaced = page(&harness, &key, LAN_ORIGIN, Some(&replace)).await;
    let connections = parsed(&replaced)["connections"].clone();
    assert_eq!(connections.as_array().map(Vec::len), Some(1));
    assert_eq!(
        (&connections[0]["id"], &connections[0]["revision"]),
        (&json!(id), &json!(2))
    );
    let old = deliver(&harness, &id, &first, "d-2", &[]).await;
    refused(&old, 401, "unauthorized");
    let delivered = deliver(&harness, &id, &second, "d-2", &[]).await;
    assert_eq!(delivered.status, 202, "{delivered:?}");

    // Neither secret is answered, in the database, or readable on disk.
    let overview = page(&harness, &key, LAN_ORIGIN, None).await;
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT to_jsonb(c)::text FROM croffle.channel_connections c \
         UNION ALL SELECT to_jsonb(e)::text FROM croffle.events e \
         UNION ALL SELECT to_jsonb(i)::text FROM croffle.channel_inbox i",
    )
    .fetch_all(&pool)
    .await
    .expect("read the rows");
    let home = PathBuf::from(std::env::var_os(ai::HOME).expect("AI home"));
    let sealed = files(&home.join("channels"));
    assert!(!sealed.is_empty(), "the secret is sealed in the AI home");
    let shown = [added.body, replaced.body, overview.body];
    for text in shown.iter().chain(&rows).chain(&sealed) {
        assert_secret_free(text);
    }
    harness.finish().await;
}

/// Migration 0073 removes legacy read grants without changing any other
/// grant permissions, array order, or valid outgoing webhook grants.
#[tokio::test(flavor = "multi_thread")]
async fn legacy_channel_grants_upgrade_without_losing_other_permissions() {
    let database = TestDb::create().await;
    let pool = database.pool().await;
    db::migrator()
        .run_to(72, pool.raw())
        .await
        .expect("migrate before channel grant change");
    let sponsor: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.devices (kind, key_hash) VALUES ('device', $1) RETURNING id",
    )
    .bind(vec![9_u8; 32])
    .fetch_one(&pool)
    .await
    .expect("insert a device");
    let discord = json!({
        "provider": "discord",
        "grants": [
            { "bot": 1, "read": true, "send": false, "react": false, "history": false },
            { "bot": 2, "read": false, "send": true, "react": false, "history": true },
            { "bot": 3, "read": true, "send": true, "react": false, "history": false },
        ],
    });
    let webhook = json!({
        "provider": "outgoing",
        "grants": [{
            "bot": 4, "send": true, "react": false, "read": false, "history": false,
        }],
    });
    for (id, identity, generation, config) in [
        ("a".repeat(32), "100", "c".repeat(64), discord),
        ("b".repeat(32), "", "d".repeat(64), webhook.clone()),
    ] {
        sqlx::query(
            "INSERT INTO croffle.channel_connections (id, sponsor, identity, generation, config) \
             VALUES ($1, $2, $3, $4, $5::jsonb)",
        )
        .bind(id)
        .bind(sponsor)
        .bind(identity)
        .bind(generation)
        .bind(config.to_string())
        .execute(&pool)
        .await
        .expect("insert a legacy channel connection");
    }

    db::migrator()
        .run_to(73, pool.raw())
        .await
        .expect("remove legacy read grants");

    let configs: Vec<(String, serde_json::Value)> =
        sqlx::query_as("SELECT id, config FROM croffle.channel_connections ORDER BY id")
            .fetch_all(&pool)
            .await
            .expect("read upgraded connections");
    assert_eq!(
        configs,
        [
            (
                "a".repeat(32),
                json!({
                    "provider": "discord",
                    "grants": [
                        { "bot": 2, "send": true, "react": false, "history": true },
                        { "bot": 3, "send": true, "react": false, "history": false },
                    ],
                })
            ),
            (
                "b".repeat(32),
                json!({
                    "provider": "outgoing",
                    "grants": [{
                        "bot": 4, "send": true, "react": false, "history": false,
                    }],
                })
            ),
        ],
        "only read-only entries are dropped; other grants keep their order and flags"
    );

    pool.close().await;
    database.drop_database().await;
}

/// Migration 0079 turns notes kept to the linked account into notes for that
/// account by its ID, and for nobody where none was linked, in the rules of
/// rooms too. No other setting changes, and the links are gone.
#[tokio::test(flavor = "multi_thread")]
async fn notes_of_a_linked_account_stay_with_it_after_the_links_go() {
    let database = TestDb::create().await;
    let pool = database.pool().await;
    db::migrator()
        .run_to(78, pool.raw())
        .await
        .expect("migrate to before the links go");
    let sponsor: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.devices (kind, key_hash) VALUES ('device', $1) RETURNING id",
    )
    .bind(vec![9_u8; 32])
    .fetch_one(&pool)
    .await
    .expect("insert a device");
    let owner = |users: Value| {
        json!({
            "memory": true, "user_profile": false, "memory_scope": "owner",
            "memory_users": users, "memory_in_rooms": true, "context": 7,
        })
    };
    let selected = |users: Value| {
        let mut rules = owner(users);
        rules["memory_scope"] = json!("selected");
        rules
    };
    let all = json!({ "memory": false, "memory_scope": "all" });
    let chosen = json!({ "memory_scope": "selected", "memory_users": ["8"] });
    let config = |provider: &str, rules: &Value, overrides: Value| {
        json!({
            "provider": provider, "enabled": false, "rules": rules, "overrides": overrides,
            "grants": [{ "bot": 1, "send": true, "react": false, "history": false }],
        })
    };
    // The linked account, the stored configuration, and what becomes of it.
    let mut bare = config("slack", &owner(json!([])), json!({}));
    bare.as_object_mut().expect("object").remove("overrides");
    let mut bare_after = bare.clone();
    bare_after["rules"] = selected(json!(["U0TESTUSER"]));
    let open = config("discord", &all, json!({ ROOM: chosen }));
    let cases = [
        // Users chosen before the scope was `owner` had no part in it.
        (
            Some(USER),
            config(
                "discord",
                &owner(json!(["8"])),
                json!({ ROOM: owner(json!([])), QUIET_ROOM: all }),
            ),
            config(
                "discord",
                &selected(json!([USER])),
                json!({ ROOM: selected(json!([USER])), QUIET_ROOM: all }),
            ),
        ),
        (
            None,
            config("discord", &all, json!({ ROOM: owner(json!(["8"])) })),
            config("discord", &all, json!({ ROOM: selected(json!([])) })),
        ),
        (Some("U0TESTUSER"), bare, bare_after),
        (Some(USER), open.clone(), open),
        (
            None,
            config("incoming", &owner(json!([])), json!({})),
            config("incoming", &selected(json!([])), json!({})),
        ),
    ];
    for (n, (linked, before, _)) in ('a'..='e').zip(&cases) {
        let id = n.to_string().repeat(32);
        let hook = before["provider"] == "incoming";
        sqlx::query(
            "INSERT INTO croffle.channel_connections (id, sponsor, identity, generation, config) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(&id)
        .bind(sponsor)
        .bind(if hook { String::new() } else { n.to_string() })
        .bind(n.to_string().repeat(64))
        .bind(before)
        .execute(&pool)
        .await
        .expect("insert a connection");
        if let Some(user) = linked {
            sqlx::query(
                "INSERT INTO croffle.channel_links (connection_id, user_id) VALUES ($1, $2)",
            )
            .bind(&id)
            .bind(*user)
            .execute(&pool)
            .await
            .expect("link an account");
        }
    }

    db::migrator()
        .run_to(79, pool.raw())
        .await
        .expect("remove the links");

    let stored: Vec<(i64, Value)> =
        sqlx::query_as("SELECT revision, config FROM croffle.channel_connections ORDER BY id")
            .fetch_all(&pool)
            .await
            .expect("read the connections");
    assert_eq!(stored.len(), cases.len());
    for ((revision, config), (_, before, after)) in stored.into_iter().zip(cases) {
        assert_eq!(config, after);
        // A page that still has the old scope must not save it back.
        assert_eq!(revision, if before == after { 1 } else { 2 });
    }
    let gone: bool = sqlx::query_scalar(
        "SELECT to_regclass('croffle.channel_links') IS NULL \
            AND to_regclass('croffle.channel_link_challenges') IS NULL",
    )
    .fetch_one(&pool)
    .await
    .expect("look for the tables");
    assert!(gone, "both tables are gone");

    pool.close().await;
    database.drop_database().await;
}

fn assert_secret_free(text: &str) {
    for secret in [SECRET, OTHER_SECRET] {
        assert!(!text.contains(secret), "a secret is disclosed");
    }
}

/// The content of every file below `dir`.
fn files(dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).expect("read a directory") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            found.extend(files(&path));
        } else {
            let content = std::fs::read(&path).expect("read a file");
            found.push(String::from_utf8_lossy(&content).into_owned());
        }
    }
    found
}

#[tokio::test]
async fn webhooks_keep_their_secret_and_take_only_signed_deliveries() {
    isolated(
        "webhooks_keep_their_secret_and_take_only_signed_deliveries",
        hooks_are_saved_and_delivered_to(),
    )
    .await;
}

#[tokio::test]
async fn webhooks_are_handed_to_another_bot_without_their_secret() {
    isolated(
        "webhooks_are_handed_to_another_bot_without_their_secret",
        hooks_change_their_bot_and_keep_their_secret(),
    )
    .await;
}

#[tokio::test]
async fn plain_http_on_another_host_takes_and_replaces_secrets() {
    isolated(
        "plain_http_on_another_host_takes_and_replaces_secrets",
        secrets_are_saved_and_replaced_over_plain_http(),
    )
    .await;
}

/// Runs `test`, whose body is `body`, in a child process with an AI home of
/// its own. The child logs everything down to `DEBUG`, which must not hold
/// a signing secret.
async fn isolated(test: &str, body: impl Future<Output = ()>) {
    if std::env::var_os(CHILD).is_some() {
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::DEBUG)
            .init();
        return body.await;
    }
    let place = tempfile::tempdir().expect("temporary directory");
    std::fs::set_permissions(place.path(), std::fs::Permissions::from_mode(0o700))
        .expect("private directory");
    let (_, module) = module_path!().split_once("::").expect("crate prefix");
    let test = format!("{module}::{test}");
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
    assert_secret_free(&stdout);
    assert_secret_free(&stderr);
}
