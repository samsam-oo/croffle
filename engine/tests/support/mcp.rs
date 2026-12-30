//! Pairing over HTTP, and MCP registrations through real authenticated RPC.

use croffle_engine::auth::{Auth, Kind};
use croffle_engine::db::PgPool;
use serde_json::{Value, json};

use super::{Harness, RawResponse};

pub const MCP: &str = "/api/mcp";
const JSON: &str = "Content-Type: application/json";

/// Issues a pairing token of `kind` and pairs it over HTTP; answers the
/// device ID and its key.
pub async fn pair(harness: &Harness, kind: Kind) -> (i64, String) {
    let token = Auth::new(harness.pool.clone())
        .issue(kind)
        .await
        .expect("issue a pairing token");
    let response = super::request_with_body(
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

pub fn bearer(key: &str) -> String {
    format!("Authorization: Bearer {key}")
}

/// The JSON body of `response`, which must have `status`.
pub fn parsed(response: &RawResponse, status: u16) -> Value {
    assert_eq!(response.status, status, "{response:?}");
    if !response.is_rpc() {
        assert_eq!(
            response.header("content-type"),
            Some("application/json"),
            "{response:?}"
        );
        response.assert_security_headers();
    }
    serde_json::from_str(&response.body).expect("JSON body")
}

pub async fn post(harness: &Harness, key: &str, body: &str) -> RawResponse {
    super::request_with_body(harness.addr(), "POST", MCP, &[JSON, &bearer(key)], body).await
}

/// Posts `body`, which must succeed; answers the listing it returns.
pub async fn changed(harness: &Harness, key: &str, body: &Value) -> Value {
    parsed(&post(harness, key, &body.to_string()).await, 200)
}

pub fn add(name: &str, url: &str, bots: Value) -> Value {
    json!({ "op": "add", "name": name, "url": url, "bot_ids": bots })
}

/// Like [`add`], called by node `node` instead of the engine.
pub fn add_on(node: impl Into<Value>, name: &str, url: &str, bots: Value) -> Value {
    let mut change = add(name, url, bots);
    change["node_id"] = node.into();
    change
}

/// Registers the program `stdio` that node `node` starts.
pub fn add_stdio(node: impl Into<Value>, name: &str, stdio: Value, bots: Value) -> Value {
    json!({ "op": "add", "name": name, "stdio": stdio, "node_id": node.into(), "bot_ids": bots })
}

/// Makes server `id` one named `name` at `url` that the engine calls.
pub fn update(id: &str, name: &str, url: &str) -> Value {
    json!({ "op": "update", "id": id, "name": name, "url": url })
}

/// Like [`update`], called by node `node` instead of the engine.
pub fn update_on(node: impl Into<Value>, id: &str, name: &str, url: &str) -> Value {
    let mut change = update(id, name, url);
    change["node_id"] = node.into();
    change
}

pub fn assign(id: &str, bots: Value) -> Value {
    json!({ "op": "assign", "id": id, "bot_ids": bots })
}

pub fn remove(id: &str) -> Value {
    json!({ "op": "remove", "id": id })
}

/// The registration `name` of `listing`.
pub fn server<'a>(listing: &'a Value, name: &str) -> &'a Value {
    listing["servers"]
        .as_array()
        .expect("servers")
        .iter()
        .find(|server| server["name"] == name)
        .unwrap_or_else(|| panic!("{name} is listed in {listing}"))
}

pub fn id_of(listing: &Value, name: &str) -> String {
    server(listing, name)["id"]
        .as_str()
        .expect("server ID")
        .to_owned()
}

/// A bot named `name`, created by `device`.
pub async fn bot(pool: &PgPool, device: i64, name: &str) -> i64 {
    sqlx::query_scalar("INSERT INTO croffle.bots (name, created_by) VALUES ($1, $2) RETURNING id")
        .bind(name)
        .bind(device)
        .fetch_one(pool)
        .await
        .expect("add bot")
}
