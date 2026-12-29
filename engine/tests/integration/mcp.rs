//! MCP server registrations over `GET`/`POST /api/mcp`: only active
//! paired devices read and write them; each `add`, `update`, `assign`, and
//! `remove` is one write of the `mcp` setting announced by one
//! `settings_changed` event; refusals store and announce nothing; names are
//! unique and registrations bounded; IDs are fresh and never reused; an
//! `update` replaces the name, target, and caller in place and checks the
//! last two only when they change; the engine's own URLs are public HTTPS
//! endpoints without credentials; and a server may instead name the node
//! that calls it, which must be active and granted `mcp`, and also `shell`
//! when the registration carries the program to start. Which bots see which
//! server is covered by the agent's `/mcp` tests in `ai_tools`.

use std::collections::BTreeSet;

use croffle_engine::auth::{Auth, Kind};
use croffle_engine::events::Events;
use croffle_engine::node_wire::{BROWSER, FILES, MCP as MCP_SCOPE, SCREEN, SHELL};
use croffle_engine::nodes;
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

/// Like [`add`], called by node `node` instead of the engine.
pub(crate) fn add_on(node: impl Into<Value>, name: &str, url: &str, bots: Value) -> Value {
    let mut change = add(name, url, bots);
    change["node_id"] = node.into();
    change
}

/// Registers the program `stdio` that node `node` starts.
pub(crate) fn add_stdio(node: impl Into<Value>, name: &str, stdio: Value, bots: Value) -> Value {
    json!({ "op": "add", "name": name, "stdio": stdio, "node_id": node.into(), "bot_ids": bots })
}

/// Makes server `id` one named `name` at `url` that the engine calls.
pub(crate) fn update(id: &str, name: &str, url: &str) -> Value {
    json!({ "op": "update", "id": id, "name": name, "url": url })
}

/// Like [`update`], called by node `node` instead of the engine.
pub(crate) fn update_on(node: impl Into<Value>, id: &str, name: &str, url: &str) -> Value {
    let mut change = update(id, name, url);
    change["node_id"] = node.into();
    change
}

/// Makes server `id` the program `stdio` that node `node` starts.
fn update_stdio(node: impl Into<Value>, id: &str, name: &str, stdio: Value) -> Value {
    json!({ "op": "update", "id": id, "name": name, "stdio": stdio, "node_id": node.into() })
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

fn node_entry(id: &str, name: &str, url: &str, node: i64, bots: Value) -> Value {
    json!({ "id": id, "name": name, "url": url, "node_id": node, "bot_ids": bots })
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

/// Each edit replaces the name, the target, and the caller as a whole, as one
/// announced write, and leaves the ID, the place, and the bots alone.
#[tokio::test]
async fn an_update_replaces_name_target_and_caller_in_place() {
    let harness = Harness::start().await;
    let pool = harness.pool.clone();
    let (device, key) = pair(&harness, Kind::Device).await;
    let (other, other_key) = pair(&harness, Kind::Device).await;
    let (node, _) = pair(&harness, Kind::Node).await;
    let bot = bot(&pool, device, "b").await;
    let url = "https://mcp.example.com/mcp";
    for (name, bots) in [
        ("First", Value::Null),
        ("Docs", json!([bot])),
        ("Last", json!([])),
    ] {
        changed(&harness, &key, &add(name, url, bots)).await;
    }
    let listing = listed(&harness, &key).await;
    let id = |name: &str| id_of(&listing, name);
    let docs = id("Docs");
    let around = |edited: Value| {
        json!({ "servers": [
            entry(&id("First"), "First", url, Value::Null),
            edited,
            entry(&id("Last"), "Last", url, json!([])),
        ]})
    };
    let mut writes = vec![mcp_changed(device); 3];

    let conflict = r#"{"error":"conflict"}"#;
    let forbidden = r#"{"error":"forbidden"}"#;
    let moved = "https://docs.example.com/v2/mcp";
    let local = "http://127.0.0.1:3845/mcp";
    let program = json!({ "command": "npx", "args": ["-y", "docs server"] });
    let bots = json!([bot]);

    // A trimmed new name, and one that differs from its own only in case.
    for name in ["Guides", "GUIDES"] {
        let change = update(&docs, &format!(" {name} "), url);
        let listing = changed(&harness, &other_key, &change).await;
        assert_eq!(listing, around(entry(&docs, name, url, bots.clone())));
        writes.push(mcp_changed(other));
    }
    // Another server's name is taken, also with a new address.
    for change in [
        update(&docs, "first", url),
        update(&docs, " LAST ", url),
        update(&docs, "First", moved),
    ] {
        post(&harness, &key, &change.to_string())
            .await
            .assert_json(409, conflict);
    }
    assert_eq!(announced(&pool).await, writes);

    let listing = changed(&harness, &key, &update(&docs, "GUIDES", moved)).await;
    assert_eq!(listing, around(entry(&docs, "GUIDES", moved, bots.clone())));
    writes.push(mcp_changed(device));

    // A node needs its scopes as for a new server.
    let to_node = update_on(node, &docs, "Local", local);
    let to_program = update_stdio(node, &docs, "Local", program.clone());
    for (scopes, refused) in [
        (SHELL, vec![&to_node, &to_program]),
        (MCP_SCOPE, vec![&to_program]),
    ] {
        nodes::grant(&pool, node, scopes).await.expect("grant");
        for change in refused {
            post(&harness, &key, &change.to_string())
                .await
                .assert_json(403, forbidden);
        }
    }
    assert_eq!(listed(&harness, &key).await, listing);
    assert_eq!(announced(&pool).await, writes);

    let listing = changed(&harness, &key, &to_node).await;
    assert_eq!(
        listing,
        around(node_entry(&docs, "Local", local, node, bots.clone()))
    );
    writes.push(mcp_changed(device));
    nodes::grant(&pool, node, MCP_SCOPE | SHELL)
        .await
        .expect("grant mcp and shell");
    let listing = changed(&harness, &key, &to_program).await;
    assert_eq!(
        listing,
        around(json!({
            "id": docs, "name": "Local", "stdio": program, "node_id": node, "bot_ids": bots,
        }))
    );
    writes.push(mcp_changed(device));
    // Without `node_id` the engine calls it again.
    let listing = changed(&harness, &key, &update(&docs, "Docs", url)).await;
    assert_eq!(listing, around(entry(&docs, "Docs", url, bots)));
    writes.push(mcp_changed(device));

    assert_eq!(listed(&harness, &other_key).await, listing);
    assert_eq!(stored(&pool).await, Some((listing, Some(device))));
    assert_eq!(announced(&pool).await, writes, "one event per edit");
    harness.finish().await;
}

/// What a server is keeps its name free to change, also when it could not be
/// registered like that any more; every other edit is checked like a new
/// registration.
#[tokio::test]
async fn a_server_that_could_not_be_added_any_more_can_still_be_renamed() {
    let harness = Harness::start().await;
    let pool = harness.pool.clone();
    let (_, key) = pair(&harness, Kind::Device).await;
    let (node, _) = pair(&harness, Kind::Node).await;
    nodes::grant(&pool, node, MCP_SCOPE | SHELL)
        .await
        .expect("grant mcp and shell");
    let figma = "http://127.0.0.1:3845/mcp";
    let public = "https://mcp.example.com/mcp";
    let bare = json!({ "command": "npx" });
    changed(&harness, &key, &add_on(node, "Figma", figma, Value::Null)).await;
    let program = add_stdio(node, "Files", bare.clone(), Value::Null);
    changed(&harness, &key, &program).await;
    let listing = changed(&harness, &key, &add("Listed", public, Value::Null)).await;
    let id = |name: &str| id_of(&listing, name);
    let (on_node, program, engine) = (id("Figma"), id("Files"), id("Listed"));

    // An address the operator has taken off the list since.
    sqlx::query(
        "UPDATE croffle.settings \
         SET value = jsonb_set(value, '{servers,2,url}', to_jsonb($1::text)) WHERE key = 'mcp'",
    )
    .bind(figma)
    .execute(&pool)
    .await
    .expect("store a URL that is not listed");
    let renamed = changed(&harness, &key, &update(&engine, "Unlisted", figma)).await;
    assert_eq!(
        server(&renamed, "Unlisted"),
        &entry(&engine, "Unlisted", figma, Value::Null)
    );
    post(
        &harness,
        &key,
        &update(&engine, "Unlisted", "http://127.0.0.1:3846/mcp").to_string(),
    )
    .await
    .assert_json(400, r#"{"error":"invalid"}"#);

    // First the node loses its scopes, then it is revoked.
    for (round, status, refusal) in [
        ("withdrawn", 403, r#"{"error":"forbidden"}"#),
        ("revoked", 400, r#"{"error":"invalid"}"#),
    ] {
        if round == "revoked" {
            Auth::new(pool.clone())
                .revoke(node)
                .await
                .expect("revoke the node");
        } else {
            nodes::grant(&pool, node, 0).await.expect("withdraw");
        }
        let names = [format!("Figma {round}"), format!("Files {round}")];
        changed(&harness, &key, &update_on(node, &on_node, &names[0], figma)).await;
        let change = update_stdio(node, &program, &names[1], bare.clone());
        let listing = changed(&harness, &key, &change).await;
        assert_eq!(
            server(&listing, &names[0]),
            &node_entry(&on_node, &names[0], figma, node, Value::Null)
        );
        assert_eq!(server(&listing, &names[1])["id"], json!(program));

        let before = announced(&pool).await.len();
        for change in [
            update_on(node, &on_node, "Moved", "http://127.0.0.1:3846/mcp"),
            update_stdio(node, &on_node, "Moved", bare.clone()),
            update_stdio(node, &program, "Moved", json!({ "command": "uvx" })),
            update_on(node, &engine, "Moved", figma),
        ] {
            post(&harness, &key, &change.to_string())
                .await
                .assert_json(status, refusal);
        }
        assert_eq!(listed(&harness, &key).await, listing);
        assert_eq!(announced(&pool).await.len(), before);
    }
    // The engine can still take it over.
    let listing = changed(&harness, &key, &update(&on_node, "Taken over", public)).await;
    assert_eq!(
        server(&listing, "Taken over"),
        &entry(&on_node, "Taken over", public, Value::Null)
    );
    harness.finish().await;
}

#[tokio::test]
async fn bad_updates_store_and_announce_nothing() {
    let harness = Harness::start().await;
    let pool = harness.pool.clone();
    let (device, key) = pair(&harness, Kind::Device).await;
    let (node, node_key) = pair(&harness, Kind::Node).await;
    nodes::grant(&pool, node, MCP_SCOPE | SHELL)
        .await
        .expect("grant mcp and shell");
    let url = "https://mcp.example.com/mcp";
    let listing = changed(&harness, &key, &add("Docs", url, json!([]))).await;
    let id = id_of(&listing, "Docs");
    let program = json!({ "command": "npx" });
    let with = |field: &str, value: Value| {
        let mut change = update(&id, "Renamed", url);
        change[field] = value;
        change
    };
    let without = |field: &str| {
        let mut change = update(&id, "Renamed", url);
        change.as_object_mut().expect("object").remove(field);
        change
    };
    let mut on_no_node = update_stdio(node, &id, "Renamed", program.clone());
    on_no_node
        .as_object_mut()
        .expect("object")
        .remove("node_id");
    let mut both = update_stdio(node, &id, "Renamed", program.clone());
    both["url"] = json!(url);

    for change in [
        without("id"),
        without("name"),
        // Exactly one target, and a program only on a node.
        without("url"),
        with("stdio", program),
        both,
        on_no_node,
        with("url", Value::Null),
        with("node_id", Value::Null),
        with("node_id", json!(0)),
        with("node_id", json!(device)),
        with("node_id", json!(node + 1000)),
        // Its bots are changed with `assign` alone.
        with("bot_ids", Value::Null),
        with("bot_ids", json!([])),
        with("headers", json!({})),
        with("id", json!("0".repeat(32))),
        with("id", json!(id.to_uppercase())),
        with("id", json!(1)),
        with("name", json!("  ")),
        with("name", json!("n".repeat(MAX_NAME + 1))),
        with("name", json!(fake_credential())),
        with("url", json!("")),
        with("url", json!("http://mcp.example.com/mcp")),
        with("url", json!("http://127.0.0.1:3845/mcp")),
        with("url", json!("stdio://files")),
        with("url", json!(format!("{url}/{}", fake_credential()))),
        update_stdio(node, &id, "Renamed", json!({ "command": "npx -y" })),
        update_stdio(
            node,
            &id,
            "Renamed",
            json!({ "command": "npx", "args": ["--token", "ab"] }),
        ),
    ] {
        let response = post(&harness, &key, &change.to_string()).await;
        assert_eq!(response.status, 400, "{change}: {response:?}");
        response.assert_json(400, r#"{"error":"invalid"}"#);
    }
    let valid = update(&id, "Renamed", url).to_string();
    post(&harness, &node_key, &valid)
        .await
        .assert_json(403, r#"{"error":"forbidden"}"#);

    assert_eq!(stored(&pool).await, Some((listing, Some(device))));
    assert_eq!(announced(&pool).await, [mcp_changed(device)]);
    harness.finish().await;
}

/// A server a node calls keeps its node through every change, next to
/// engine servers whose form is as before, and outlives the node.
#[tokio::test]
async fn a_server_may_name_the_node_that_calls_it() {
    let harness = Harness::start().await;
    let pool = harness.pool.clone();
    let (device, key) = pair(&harness, Kind::Device).await;
    let (node, _) = pair(&harness, Kind::Node).await;
    let bot = bot(&pool, device, "b").await;
    nodes::grant(&pool, node, MCP_SCOPE)
        .await
        .expect("grant mcp");

    let docs = "https://docs.example.com/mcp";
    let figma = "http://127.0.0.1:3845/mcp";
    let intranet = "https://tools.internal/mcp";
    let files = "stdio://files";
    changed(&harness, &key, &add("Docs", docs, Value::Null)).await;
    changed(&harness, &key, &add_on(node, "Figma", figma, json!([bot]))).await;
    changed(
        &harness,
        &key,
        &add_on(node, "Intranet", intranet, Value::Null),
    )
    .await;
    let listing = changed(&harness, &key, &add_on(node, "Files", files, json!([]))).await;
    let id = |name: &str| id_of(&listing, name);
    let expected = |figma_bots: Value| {
        json!({ "servers": [
            entry(&id("Docs"), "Docs", docs, Value::Null),
            node_entry(&id("Figma"), "Figma", figma, node, figma_bots),
            node_entry(&id("Intranet"), "Intranet", intranet, node, Value::Null),
            node_entry(&id("Files"), "Files", files, node, json!([])),
        ]})
    };
    assert_eq!(listing, expected(json!([bot])));
    assert_eq!(listed(&harness, &key).await, listing);
    assert_eq!(stored(&pool).await, Some((listing.clone(), Some(device))));

    // Names are unique across callers.
    post(
        &harness,
        &key,
        &add_on(node, "docs", figma, Value::Null).to_string(),
    )
    .await
    .assert_json(409, r#"{"error":"conflict"}"#);

    // Without its grant, or gone for good, the node keeps its servers,
    // which can still be reassigned and removed but not joined by more.
    nodes::grant(&pool, node, 0).await.expect("withdraw");
    let more = add_on(node, "More", figma, Value::Null).to_string();
    post(&harness, &key, &more)
        .await
        .assert_json(403, r#"{"error":"forbidden"}"#);
    let listing = changed(&harness, &key, &assign(&id("Figma"), Value::Null)).await;
    assert_eq!(listing, expected(Value::Null));
    Auth::new(pool.clone())
        .revoke(node)
        .await
        .expect("revoke the node");
    post(&harness, &key, &more)
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);
    let listing = changed(&harness, &key, &assign(&id("Figma"), json!([bot]))).await;
    assert_eq!(listing, expected(json!([bot])));
    for name in ["Figma", "Intranet", "Files"] {
        changed(&harness, &key, &remove(&id(name))).await;
    }
    assert_eq!(
        listed(&harness, &key).await,
        json!({ "servers": [entry(&id("Docs"), "Docs", docs, Value::Null)] })
    );
    harness.finish().await;
}

#[tokio::test]
async fn a_node_server_needs_a_granted_node_and_a_plain_url() {
    let harness = Harness::start().await;
    let pool = harness.pool.clone();
    let (device, key) = pair(&harness, Kind::Device).await;
    let (node, _) = pair(&harness, Kind::Node).await;
    let (pending, _) = pair(&harness, Kind::Node).await;
    let (other, _) = pair(&harness, Kind::Node).await;
    nodes::grant(&pool, node, MCP_SCOPE)
        .await
        .expect("grant mcp");
    nodes::grant(&pool, other, SHELL | FILES | SCREEN | BROWSER)
        .await
        .expect("grant everything else");
    let figma = "http://127.0.0.1:3845/mcp";

    // No other scope implies `mcp`.
    for ungranted in [pending, other] {
        for url in [figma, "stdio://files"] {
            let body = add_on(ungranted, "Figma", url, Value::Null).to_string();
            post(&harness, &key, &body)
                .await
                .assert_json(403, r#"{"error":"forbidden"}"#);
        }
    }

    let mut assigned = assign(&"0".repeat(32), Value::Null);
    assigned["node_id"] = json!(node);
    let mut refused = vec![
        assigned,
        // The node is an active node's ID; null does not mean the engine.
        add_on(Value::Null, "Figma", figma, Value::Null),
        add_on(0, "Figma", figma, Value::Null),
        add_on(-node, "Figma", figma, Value::Null),
        add_on(node.to_string(), "Figma", figma, Value::Null),
        add_on(1.5, "Figma", figma, Value::Null),
        add_on(device, "Figma", figma, Value::Null),
        add_on(other + 1000, "Figma", figma, Value::Null),
        // Only a node calls these.
        add("Figma", figma, Value::Null),
        add("Files", "stdio://files", Value::Null),
    ];
    let credential = format!("https://mcp.example.com/{}", fake_credential());
    let password = format!("http://user:{}@localhost/mcp", support::FAKE_PASSWORD);
    let long = format!("http://localhost/{}", "p".repeat(MAX_URL));
    refused.extend(
        [
            "",
            "stdio://",
            "stdio://../files",
            "stdio:///usr/bin/files",
            "stdio://files --root /",
            "file:///usr/bin/files",
            "http://127.0.0.1:3845/mcp?key=1",
            "http://127.0.0.1:3845/mcp#tools",
            "http://127.0.0.1:3845/mcp ",
            "HTTP://127.0.0.1:3845/mcp",
            credential.as_str(),
            password.as_str(),
            long.as_str(),
        ]
        .map(|url| add_on(node, "Figma", url, Value::Null)),
    );
    for body in &refused {
        let response = post(&harness, &key, &body.to_string()).await;
        assert_eq!(response.status, 400, "{body}: {response:?}");
        response.assert_json(400, r#"{"error":"invalid"}"#);
    }
    assert_eq!(stored(&pool).await, None);
    assert!(announced(&pool).await.is_empty());
    harness.finish().await;
}

/// A program entered by a device needs both scopes on its node, is stored
/// and listed exactly as entered without a URL, and is announced without
/// its command.
#[tokio::test]
async fn a_program_needs_mcp_and_shell_on_its_node() {
    let harness = Harness::start().await;
    let pool = harness.pool.clone();
    let (device, key) = pair(&harness, Kind::Device).await;
    let (node, node_key) = pair(&harness, Kind::Node).await;
    let program = json!({ "command": "npx", "args": ["-y", "files server", "/home/me/My Files"] });
    let body = add_stdio(node, "Files", program.clone(), Value::Null);
    let forbidden = r#"{"error":"forbidden"}"#;

    for scopes in [0, MCP_SCOPE, SHELL, SHELL | FILES | SCREEN | BROWSER] {
        nodes::grant(&pool, node, scopes).await.expect("grant");
        post(&harness, &key, &body.to_string())
            .await
            .assert_json(403, forbidden);
    }
    nodes::grant(&pool, node, MCP_SCOPE | SHELL)
        .await
        .expect("grant mcp and shell");
    post(&harness, &node_key, &body.to_string())
        .await
        .assert_json(403, forbidden);
    assert_eq!(stored(&pool).await, None);
    assert!(announced(&pool).await.is_empty());

    changed(&harness, &key, &body).await;
    // Arguments may be left out and come back as none.
    let bare = add_stdio(node, "Bare", json!({ "command": "/opt/mcp" }), json!([]));
    let listing = changed(&harness, &key, &bare).await;
    let files = id_of(&listing, "Files");
    let expected = |bots: Value| {
        json!({ "servers": [
            { "id": files, "name": "Files", "stdio": program, "node_id": node, "bot_ids": bots },
            {
                "id": id_of(&listing, "Bare"), "name": "Bare",
                "stdio": { "command": "/opt/mcp", "args": [] },
                "node_id": node, "bot_ids": [],
            },
        ]})
    };
    assert_eq!(listing, expected(Value::Null));
    assert_eq!(listed(&harness, &key).await, listing);
    assert_eq!(stored(&pool).await, Some((listing.clone(), Some(device))));

    // Losing a scope stops new programs, not changes to the listed ones.
    nodes::grant(&pool, node, MCP_SCOPE)
        .await
        .expect("withdraw shell");
    let more = add_stdio(node, "More", program.clone(), Value::Null);
    post(&harness, &key, &more.to_string())
        .await
        .assert_json(403, forbidden);
    let reassigned = changed(&harness, &key, &assign(&files, json!([]))).await;
    assert_eq!(reassigned, expected(json!([])));
    changed(&harness, &key, &remove(&files)).await;
    assert_eq!(
        announced(&pool).await,
        vec![mcp_changed(device); 4],
        "events name only the setting"
    );
    harness.finish().await;
}

#[tokio::test]
async fn bad_programs_are_refused_and_never_stored() {
    let harness = Harness::start().await;
    let pool = harness.pool.clone();
    let (device, key) = pair(&harness, Kind::Device).await;
    let (node, _) = pair(&harness, Kind::Node).await;
    nodes::grant(&pool, node, MCP_SCOPE | SHELL)
        .await
        .expect("grant mcp and shell");
    let program = json!({ "command": "npx", "args": ["-y"] });
    let valid = add_stdio(node, "Files", program.clone(), Value::Null);
    let with = |field: &str, value: Value| {
        let mut body = valid.clone();
        body[field] = value;
        body
    };
    let without = |field: &str| {
        let mut body = valid.clone();
        body.as_object_mut().expect("object").remove(field);
        body
    };
    let mut refused = vec![
        // Exactly one of `url` and `stdio`, and a program only on a node.
        without("stdio"),
        without("node_id"),
        with("url", json!("stdio://files")),
        with("url", json!("")),
        with("url", Value::Null),
        with("stdio", Value::Null),
        with("node_id", Value::Null),
        with("node_id", json!(device)),
        with("node_id", json!(node + 1000)),
        with("command", json!("npx")),
    ];
    let password = format!("postgres://u:{}@localhost/db", support::FAKE_PASSWORD);
    refused.extend(
        [
            json!("npx -y"),
            json!({}),
            json!({ "args": [] }),
            json!({ "command": "npx", "args": null }),
            json!({ "command": "npx", "env": { "A": "b" } }),
            json!({ "command": "" }),
            json!({ "command": "npx -y" }),
            json!({ "command": "./server" }),
            json!({ "command": "npx", "args": ["a\u{202e}b"] }),
            json!({ "command": "npx", "args": vec![""; 65] }),
            json!({ "command": "npx", "args": ["a".repeat(2048)] }),
            json!({ "command": "npx", "args": ["--token", "ab"] }),
            json!({ "command": "npx", "args": [fake_credential()] }),
            json!({ "command": "npx", "args": [password] }),
        ]
        .map(|stdio| with("stdio", stdio)),
    );
    let mut assigned = assign(&"0".repeat(32), Value::Null);
    assigned["stdio"] = program;
    refused.push(assigned);
    for body in &refused {
        let response = post(&harness, &key, &body.to_string()).await;
        assert_eq!(response.status, 400, "{body}: {response:?}");
        response.assert_json(400, r#"{"error":"invalid"}"#);
    }
    assert_eq!(stored(&pool).await, None);
    assert!(announced(&pool).await.is_empty());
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
