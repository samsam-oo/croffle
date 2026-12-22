//! Remote MCP server registrations over `GET`/`POST /api/mcp`: only active
//! paired devices read and write them; each `add`, `assign`, and `remove`
//! is one write of the `mcp` setting announced by one `settings_changed`
//! event; refusals store and announce nothing; names are unique and
//! registrations bounded; IDs are fresh and never reused; and URLs are
//! public HTTPS endpoints without credentials. Which bots see which server
//! is covered by the agent's `/mcp` tests in `ai_tools`.

use std::collections::BTreeSet;

use croffle_engine::auth::{Auth, Kind};
use croffle_engine::events::Events;
use croffle_engine::settings::EVENT_KIND;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::support::{self, Harness, RawResponse};

const MCP: &str = "/api/mcp";
const JSON: &str = "Content-Type: application/json";
/// Most bytes of a `POST /api/mcp` body.
const MAX_BODY: usize = 16 * 1024;
/// Most registrations.
const MAX_SERVERS: usize = 32;
/// Most bot IDs of one registration.
const MAX_BOTS: usize = 128;
/// Most bytes of a registration's URL.
const MAX_URL: usize = 1024;
/// Most bytes of a registration's trimmed name.
const MAX_NAME: usize = 64;

/// Issues a pairing token of `kind` and pairs it over HTTP; answers the
/// device ID and its key.
pub(crate) async fn pair(harness: &Harness, kind: Kind) -> (i64, String) {
    let token = Auth::new(harness.pool.clone())
        .issue(kind)
        .await
        .expect("issue a pairing token");
    let response = support::request_with_body(
        harness.addr(),
        "POST",
        "/api/pair",
        &[JSON],
        &json!({ "token": token, "kind": kind.as_str() }).to_string(),
    )
    .await;
    let body = parsed(&response, 200);
    (
        body["id"].as_i64().expect("device ID"),
        body["key"].as_str().expect("device key").to_owned(),
    )
}

fn bearer(key: &str) -> String {
    format!("Authorization: Bearer {key}")
}

/// The JSON body of `response`, which must have `status`.
fn parsed(response: &RawResponse, status: u16) -> Value {
    assert_eq!(response.status, status, "{response:?}");
    assert_eq!(
        response.header("content-type"),
        Some("application/json"),
        "{response:?}"
    );
    response.assert_security_headers();
    serde_json::from_str(&response.body).expect("JSON body")
}

async fn get(harness: &Harness, key: &str) -> RawResponse {
    support::request(harness.addr(), "GET", MCP, &[&bearer(key)]).await
}

/// The registrations as `GET /api/mcp` lists them.
async fn listed(harness: &Harness, key: &str) -> Value {
    parsed(&get(harness, key).await, 200)
}

async fn post(harness: &Harness, key: &str, body: &str) -> RawResponse {
    support::request_with_body(harness.addr(), "POST", MCP, &[JSON, &bearer(key)], body).await
}

/// Posts `body`, which must succeed; answers the listing it returns.
pub(crate) async fn changed(harness: &Harness, key: &str, body: &Value) -> Value {
    parsed(&post(harness, key, &body.to_string()).await, 200)
}

pub(crate) fn add(name: &str, url: &str, bots: Value) -> Value {
    json!({ "op": "add", "name": name, "url": url, "bot_ids": bots })
}

pub(crate) fn assign(id: &str, bots: Value) -> Value {
    json!({ "op": "assign", "id": id, "bot_ids": bots })
}

pub(crate) fn remove(id: &str) -> Value {
    json!({ "op": "remove", "id": id })
}

/// The registration `name` of `listing`.
fn server<'a>(listing: &'a Value, name: &str) -> &'a Value {
    listing["servers"]
        .as_array()
        .expect("servers")
        .iter()
        .find(|server| server["name"] == name)
        .unwrap_or_else(|| panic!("{name} is listed in {listing}"))
}

pub(crate) fn id_of(listing: &Value, name: &str) -> String {
    server(listing, name)["id"]
        .as_str()
        .expect("server ID")
        .to_owned()
}

/// Asserts that `id` is 32 lower-case hexadecimal digits.
fn assert_id(id: &str) {
    assert_eq!(id.len(), 32, "{id}");
    assert!(
        id.bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
        "{id}"
    );
}

fn entry(id: &str, name: &str, url: &str, bots: Value) -> Value {
    json!({ "id": id, "name": name, "url": url, "bot_ids": bots })
}

/// A bot named `name`, created by `device`.
pub(crate) async fn bot(pool: &PgPool, device: i64, name: &str) -> i64 {
    sqlx::query_scalar("INSERT INTO croffle.bots (name, created_by) VALUES ($1, $2) RETURNING id")
        .bind(name)
        .bind(device)
        .fetch_one(pool)
        .await
        .expect("add bot")
}

/// The stored `mcp` setting and its writer, if any.
async fn stored(pool: &PgPool) -> Option<(Value, Option<i64>)> {
    sqlx::query_as("SELECT value, updated_by FROM croffle.settings WHERE key = 'mcp'")
        .fetch_optional(pool)
        .await
        .expect("read the mcp setting")
}

/// The `settings_changed` events: actor, bot, session, and text.
async fn announced(pool: &PgPool) -> Vec<(i64, i64, i64, String)> {
    let events = Events::new(pool.clone());
    let mut announced = Vec::new();
    let mut after = 0;
    loop {
        let page = events.page(after).await.expect("read events");
        let Some(last) = page.last() else {
            return announced;
        };
        after = last.cursor;
        announced.extend(
            page.into_iter()
                .filter(|event| event.kind == EVENT_KIND)
                .map(|event| (event.actor_id, event.bot_id, event.session_id, event.text)),
        );
    }
}

fn mcp_changed(device: i64) -> (i64, i64, i64, String) {
    (device, 0, 0, "mcp".to_owned())
}

#[tokio::test]
async fn registrations_are_stored_listed_and_announced() {
    let harness = Harness::start().await;
    let pool = harness.pool.clone();
    let (device, key) = pair(&harness, Kind::Device).await;
    let (other, other_key) = pair(&harness, Kind::Device).await;
    let first = bot(&pool, device, "first").await;
    let second = bot(&pool, device, "second").await;
    let third = bot(&pool, device, "third").await;
    assert_eq!(listed(&harness, &key).await, json!({ "servers": [] }));
    assert_eq!(stored(&pool).await, None);

    let docs = "https://docs.example.com/mcp";
    let tickets = "https://mcp.example.com:8443/v1/tickets";
    let search = "https://search.example.com/mcp/";
    let idle = "https://idle.example.com/mcp";
    changed(&harness, &key, &add("Docs", docs, Value::Null)).await;
    // Selected bots come back sorted; the name trimmed.
    changed(
        &harness,
        &key,
        &add("  Tickets ", tickets, json!([third, first])),
    )
    .await;
    changed(
        &harness,
        &other_key,
        &add("Search", search, json!([second])),
    )
    .await;
    let listing = changed(&harness, &key, &add("Idle", idle, json!([]))).await;

    let ids: Vec<String> = ["Docs", "Tickets", "Search", "Idle"]
        .iter()
        .map(|name| id_of(&listing, name))
        .collect();
    for id in &ids {
        assert_id(id);
    }
    assert_eq!(ids.iter().collect::<BTreeSet<_>>().len(), ids.len());
    let expected = json!({ "servers": [
        entry(&ids[0], "Docs", docs, Value::Null),
        entry(&ids[1], "Tickets", tickets, json!([first, third])),
        entry(&ids[2], "Search", search, json!([second])),
        entry(&ids[3], "Idle", idle, json!([])),
    ]});
    assert_eq!(listing, expected, "POST answers the whole listing");
    assert_eq!(listed(&harness, &key).await, expected);
    assert_eq!(
        listed(&harness, &other_key).await,
        expected,
        "every device sees the same"
    );
    assert_eq!(stored(&pool).await, Some((expected.clone(), Some(device))));

    // Reassigning keeps the endpoint, name, ID, and order; an unchanged
    // assignment is still written and announced.
    changed(&harness, &other_key, &assign(&ids[0], json!([second]))).await;
    changed(&harness, &key, &assign(&ids[3], Value::Null)).await;
    let listing = changed(&harness, &key, &assign(&ids[2], json!([second]))).await;
    let expected = json!({ "servers": [
        entry(&ids[0], "Docs", docs, json!([second])),
        entry(&ids[1], "Tickets", tickets, json!([first, third])),
        entry(&ids[2], "Search", search, json!([second])),
        entry(&ids[3], "Idle", idle, Value::Null),
    ]});
    assert_eq!(listing, expected);
    assert_eq!(listed(&harness, &other_key).await, expected);

    // Removing keeps the others in their order; the same name and URL
    // registered again get a new ID, and the removed one is gone for good.
    let listing = changed(&harness, &other_key, &remove(&ids[1])).await;
    assert_eq!(
        listing,
        json!({ "servers": [
            entry(&ids[0], "Docs", docs, json!([second])),
            entry(&ids[2], "Search", search, json!([second])),
            entry(&ids[3], "Idle", idle, Value::Null),
        ]})
    );
    let listing = changed(&harness, &key, &add("Tickets", tickets, json!([first]))).await;
    let again = id_of(&listing, "Tickets");
    assert_id(&again);
    assert!(!ids.contains(&again), "a removed ID is never reused");
    for refused in [assign(&ids[1], Value::Null), remove(&ids[1])] {
        post(&harness, &key, &refused.to_string())
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
    }
    let expected = json!({ "servers": [
        entry(&ids[0], "Docs", docs, json!([second])),
        entry(&ids[2], "Search", search, json!([second])),
        entry(&ids[3], "Idle", idle, Value::Null),
        entry(&again, "Tickets", tickets, json!([first])),
    ]});
    assert_eq!(listed(&harness, &key).await, expected);
    assert_eq!(stored(&pool).await, Some((expected, Some(device))));

    // Removing every registration leaves an empty listing.
    for id in [&ids[0], &ids[2], &ids[3], &again] {
        changed(&harness, &key, &remove(id)).await;
    }
    assert_eq!(listed(&harness, &key).await, json!({ "servers": [] }));

    let mut writes = vec![
        mcp_changed(device),
        mcp_changed(device),
        mcp_changed(other),
        mcp_changed(device),
        mcp_changed(other),
        mcp_changed(device),
        mcp_changed(device),
        mcp_changed(other),
        mcp_changed(device),
    ];
    writes.extend(std::iter::repeat_n(mcp_changed(device), 4));
    assert_eq!(announced(&pool).await, writes, "one event per write");
    harness.finish().await;
}

#[tokio::test]
async fn only_active_devices_read_and_write_and_refusals_leave_no_trace() {
    let harness = Harness::start().await;
    let pool = harness.pool.clone();
    let addr = harness.addr();
    let (device, key) = pair(&harness, Kind::Device).await;
    let (_, node_key) = pair(&harness, Kind::Node).await;
    let bot = bot(&pool, device, "b").await;
    let url = "https://mcp.example.com/mcp";
    let valid = add("Docs", url, json!([bot])).to_string();

    let unauthorized = r#"{"error":"unauthorized"}"#;
    support::request(addr, "GET", MCP, &[])
        .await
        .assert_json(401, unauthorized);
    support::request_with_body(addr, "POST", MCP, &[JSON], &valid)
        .await
        .assert_json(401, unauthorized);
    let wrong = "0".repeat(64);
    get(&harness, &wrong).await.assert_json(401, unauthorized);
    post(&harness, &wrong, &valid)
        .await
        .assert_json(401, unauthorized);
    get(&harness, &node_key)
        .await
        .assert_json(403, r#"{"error":"forbidden"}"#);
    post(&harness, &node_key, &valid)
        .await
        .assert_json(403, r#"{"error":"forbidden"}"#);
    support::request(addr, "PUT", MCP, &[&bearer(&key)])
        .await
        .assert_json(405, r#"{"error":"method_not_allowed"}"#);
    support::request_with_body(
        addr,
        "POST",
        MCP,
        &["Content-Type: text/plain", &bearer(&key)],
        &valid,
    )
    .await
    .assert_json(415, r#"{"error":"unsupported_media_type"}"#);

    let listing = changed(&harness, &key, &add("Kept", url, Value::Null)).await;
    let kept = id_of(&listing, "Kept");
    let unknown_bot = bot + 1000;
    let unknown_id = "0".repeat(32);
    let ids: Vec<i64> = (1..=i64::try_from(MAX_BOTS).expect("bound") + 1).collect();
    let mut bodies: Vec<String> = [
        // `bot_ids` is mandatory: null for every bot, else positive,
        // unique, existing bot IDs.
        json!({ "op": "add", "name": "Docs", "url": url }),
        json!({ "op": "assign", "id": kept }),
        add("Docs", url, json!([bot, bot])),
        add("Docs", url, json!([0])),
        add("Docs", url, json!([-1])),
        add("Docs", url, json!([unknown_bot])),
        add("Docs", url, json!([bot.to_string()])),
        add("Docs", url, json!([null])),
        add("Docs", url, json!(bot)),
        add("Docs", url, json!("all")),
        add("Docs", url, json!({})),
        add("Docs", url, json!(ids)),
        add("Docs", url, json!([i64::MAX])),
        assign(&kept, json!([unknown_bot])),
        assign(&kept, json!([bot, bot])),
        // Names: a trimmed 1 to 64 bytes.
        add("", url, Value::Null),
        add("   ", url, Value::Null),
        add(&"n".repeat(MAX_NAME + 1), url, Value::Null),
        add(&"é".repeat(MAX_NAME / 2 + 1), url, Value::Null),
        json!({ "op": "add", "name": 7, "url": url, "bot_ids": null }),
        json!({ "op": "add", "name": null, "url": url, "bot_ids": null }),
        // URLs; the URL rules themselves have their own test.
        json!({ "op": "add", "name": "Docs", "bot_ids": null }),
        add("Docs", "", Value::Null),
        json!({ "op": "add", "name": "Docs", "url": 1, "bot_ids": null }),
        // Unknown or immutable fields, IDs, and operations.
        json!({ "op": "add", "name": "Docs", "url": url, "bot_ids": null, "id": kept }),
        json!({ "op": "add", "name": "Docs", "url": url, "bot_ids": null, "headers": {} }),
        json!({ "op": "add", "name": "Docs", "url": url, "bot_ids": null, "command": "sh" }),
        json!({ "op": "assign", "id": kept, "bot_ids": null, "url": url }),
        json!({ "op": "assign", "id": kept, "bot_ids": null, "name": "Renamed" }),
        json!({ "op": "remove", "id": kept, "bot_ids": null }),
        assign(&unknown_id, Value::Null),
        remove(&unknown_id),
        remove(&kept.to_uppercase()),
        remove(""),
        json!({ "op": "remove", "id": 1 }),
        json!({ "op": "remove" }),
        json!({ "op": "rename", "id": kept, "name": "Renamed" }),
        json!({ "op": "list" }),
        json!({ "op": null }),
        json!({ "name": "Docs", "url": url, "bot_ids": null }),
        json!({ "servers": [] }),
        json!([]),
        json!(null),
        json!({}),
    ]
    .iter()
    .map(Value::to_string)
    .collect();
    bodies.extend([
        format!(r#"{{"op":"add","name":"Docs","name":"Other","url":"{url}","bot_ids":null}}"#),
        format!(r#"{{"op":"remove","op":"add","name":"Docs","url":"{url}","bot_ids":null}}"#),
        format!("{valid} {valid}"),
        String::new(),
    ]);
    for body in &bodies {
        post(&harness, &key, body)
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
    }
    let padded = format!("{valid}{}", " ".repeat(MAX_BODY + 1 - valid.len()));
    post(&harness, &key, &padded)
        .await
        .assert_json(413, r#"{"error":"payload_too_large"}"#);

    let expected = json!({ "servers": [entry(&kept, "Kept", url, Value::Null)] });
    assert_eq!(listed(&harness, &key).await, expected);
    assert_eq!(stored(&pool).await, Some((expected.clone(), Some(device))));
    assert_eq!(
        announced(&pool).await,
        [mcp_changed(device)],
        "refusals announce nothing"
    );
    let refusals = announced(&pool).await.len();

    // A revoked device can no longer read or write.
    Auth::new(pool.clone())
        .revoke(device)
        .await
        .expect("revoke the device");
    get(&harness, &key).await.assert_json(401, unauthorized);
    post(&harness, &key, &valid)
        .await
        .assert_json(401, unauthorized);
    post(&harness, &key, &remove(&kept).to_string())
        .await
        .assert_json(401, unauthorized);
    assert_eq!(announced(&pool).await.len(), refusals);
    let (_, fresh) = pair(&harness, Kind::Device).await;
    assert_eq!(listed(&harness, &fresh).await, expected);
    assert_eq!(stored(&pool).await.map(|(value, _)| value), Some(expected));
    harness.finish().await;
}

/// A name of exactly [`MAX_NAME`] bytes, mostly two-byte characters,
/// unique per `n`.
fn largest_name(n: usize) -> String {
    format!("{n:03}x{}", "é".repeat((MAX_NAME - 4) / 2))
}

#[tokio::test]
async fn names_are_unique_and_registrations_bounded() {
    let harness = Harness::start().await;
    let pool = harness.pool.clone();
    let (device, key) = pair(&harness, Kind::Device).await;

    // The largest registration: a 64-byte name, a 1 KiB URL, and 128 bots.
    let mut bots: Vec<i64> = sqlx::query_scalar(
        "INSERT INTO croffle.bots (name, created_by) \
         SELECT 'bot ' || n, $1 FROM generate_series(1, $2) n RETURNING id",
    )
    .bind(device)
    .bind(i32::try_from(MAX_BOTS).expect("bound"))
    .fetch_all(&pool)
    .await
    .expect("add bots");
    bots.sort_unstable();
    let prefix = "https://mcp.example.com/";
    let long_url = |n: usize| format!("{prefix}{n:03}{}", "p".repeat(MAX_URL - prefix.len() - 3));
    let largest = |n: usize| add(&largest_name(n), &long_url(n), json!(bots));
    assert_eq!(long_url(0).len(), MAX_URL);
    let name = largest_name(0);
    assert_eq!(name.len(), MAX_NAME);
    let listing = changed(&harness, &key, &largest(0)).await;
    assert_eq!(
        server(&listing, &name),
        &entry(&id_of(&listing, &name), &name, &long_url(0), json!(bots))
    );
    let too_long = format!("{}q", long_url(1));
    post(
        &harness,
        &key,
        &add("Long", &too_long, Value::Null).to_string(),
    )
    .await
    .assert_json(400, r#"{"error":"invalid"}"#);

    // Display names are unique, ignoring case and surrounding space.
    let url = "https://docs.example.com/mcp";
    changed(&harness, &key, &add("Docs", url, Value::Null)).await;
    for duplicate in ["Docs", "docs", " DOCS  "] {
        post(
            &harness,
            &key,
            &add(duplicate, "https://other.example.com/mcp", Value::Null).to_string(),
        )
        .await
        .assert_json(409, r#"{"error":"conflict"}"#);
    }

    // Up to 32 registrations, each as large as allowed, fit together.
    for n in 2..MAX_SERVERS {
        changed(&harness, &key, &largest(n)).await;
    }
    let listing = listed(&harness, &key).await;
    assert_eq!(
        listing["servers"].as_array().map(Vec::len),
        Some(MAX_SERVERS)
    );
    post(
        &harness,
        &key,
        &add("One more", "https://more.example.com/mcp", Value::Null).to_string(),
    )
    .await
    .assert_json(429, r#"{"error":"limited"}"#);
    assert_eq!(listed(&harness, &key).await, listing);
    assert_eq!(stored(&pool).await, Some((listing.clone(), Some(device))));
    assert_eq!(announced(&pool).await.len(), MAX_SERVERS);

    // Removing one makes room again.
    let id = id_of(&listing, "Docs");
    changed(&harness, &key, &remove(&id)).await;
    let listing = changed(
        &harness,
        &key,
        &add("One more", "https://more.example.com/mcp", Value::Null),
    )
    .await;
    assert_ne!(id_of(&listing, "One more"), id);
    harness.finish().await;
}

/// Credential-shaped text built at runtime, so no such literal is in the
/// repository.
fn fake_credential() -> String {
    format!("sk-{}-{}", "proj", "Ab1".repeat(14))
}

#[tokio::test]
async fn urls_are_public_https_endpoints_without_credentials() {
    let harness = Harness::start().await;
    let (_, key) = pair(&harness, Kind::Device).await;
    let fake_password = support::FAKE_PASSWORD;
    let refused = [
        "mcp.example.com/mcp".to_owned(),
        "/mcp".to_owned(),
        "http://mcp.example.com/mcp".to_owned(),
        "ftp://mcp.example.com/mcp".to_owned(),
        "file:///etc/passwd".to_owned(),
        "ws://mcp.example.com/mcp".to_owned(),
        format!("https://user:{fake_password}@mcp.example.com/mcp"),
        "https://user@mcp.example.com/mcp".to_owned(),
        format!("https://mcp.example.com/mcp?token={fake_password}"),
        "https://mcp.example.com/mcp?".to_owned(),
        "https://mcp.example.com/mcp#tools".to_owned(),
        "https://mcp.example.com/mcp#".to_owned(),
        "https:///mcp".to_owned(),
        "https://mcp.example.com/m cp".to_owned(),
        "https://mcp.example.com/mcp\n".to_owned(),
        " https://mcp.example.com/mcp".to_owned(),
        "https://mcp.example.com/mcp ".to_owned(),
        "https://mcp.example.com/\tmcp".to_owned(),
        format!("https://mcp.example.com/{}", fake_credential()),
        // Loopback, private, and local endpoints need the operator's allow
        // list.
        "http://127.0.0.1:8080/mcp".to_owned(),
        "http://localhost:8080/mcp".to_owned(),
        "https://127.0.0.1/mcp".to_owned(),
        "https://10.0.0.1/mcp".to_owned(),
        "https://[::1]/mcp".to_owned(),
        "https://169.254.169.254/latest".to_owned(),
        "https://203.0.113.7/mcp".to_owned(),
        "https://localhost/mcp".to_owned(),
        "https://engine.localhost/mcp".to_owned(),
        "https://printer.local/mcp".to_owned(),
        "https://tools.internal/mcp".to_owned(),
        "https://nas.home.arpa/mcp".to_owned(),
        "https://intranet/mcp".to_owned(),
    ];
    for url in &refused {
        post(&harness, &key, &add("Docs", url, Value::Null).to_string())
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
    }
    assert_eq!(listed(&harness, &key).await, json!({ "servers": [] }));
    assert_eq!(stored(&harness.pool).await, None);
    assert!(announced(&harness.pool).await.is_empty());
    harness.finish().await;
}
