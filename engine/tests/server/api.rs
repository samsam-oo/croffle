//! HTTP pairing bootstrap and paired domain RPC behavior.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use croffle_engine::auth::{Auth, Kind};
use croffle_engine::events::Events;
use croffle_proto::v1;
use serde_json::{Value, json};

use crate::support::{self, Harness, RawResponse};

const JSON: &str = "Content-Type: application/json";

async fn post(addr: SocketAddr, target: &str, headers: &[&str], body: &str) -> RawResponse {
    let response = support::request_with_body(addr, "POST", target, headers, body).await;
    if target == "/api/pair" {
        response.assert_security_headers();
        assert_eq!(response.header("content-type"), Some("application/json"));
    }
    response
}

fn parse(response: &RawResponse) -> Value {
    serde_json::from_str(&response.body).expect("JSON body")
}

/// Issues a token directly and pairs it through `POST /api/pair`.
async fn pair(harness: &Harness, kind: Kind) -> (i64, String) {
    pair_with(harness, kind, &[]).await
}

/// Like [`pair`], with `extra` headers on the pairing request.
async fn pair_with(harness: &Harness, kind: Kind, extra: &[&str]) -> (i64, String) {
    let token = Auth::new(harness.pool.clone())
        .issue(kind)
        .await
        .expect("issue a pairing token");
    let headers: Vec<&str> = [JSON].into_iter().chain(extra.iter().copied()).collect();
    let response = post(
        harness.addr(),
        "/api/pair",
        &headers,
        &pair_body(&token, kind),
    )
    .await;
    assert_eq!(response.status, 200, "{response:?}");
    let body = parse(&response);
    let id = body["id"].as_i64().expect("numeric id");
    let key = body["key"].as_str().expect("string key").to_owned();
    assert!(id > 0, "{body}");
    assert_eq!(body["kind"], kind.as_str(), "{body}");
    assert_eq!(
        body.as_object().map(|fields| fields.len()),
        Some(3),
        "{body}"
    );
    (id, key)
}

fn pair_body(token: &str, kind: Kind) -> String {
    format!(r#"{{"token":"{token}","kind":"{}"}}"#, kind.as_str())
}

fn bearer(key: &str) -> String {
    format!("Authorization: Bearer {key}")
}

async fn bots(addr: SocketAddr, key: &str) -> RawResponse {
    support::request(addr, "GET", "/api/bots", &[&bearer(key)]).await
}

async fn tree(addr: SocketAddr, key: &str) -> RawResponse {
    support::request(addr, "GET", "/api/chat/tree", &[&bearer(key)]).await
}

#[tokio::test]
async fn pairing_redeems_a_token_exactly_once() {
    let harness = Harness::start().await;
    let token = Auth::new(harness.pool.clone())
        .issue(Kind::Device)
        .await
        .expect("issue a pairing token");
    let body = pair_body(&token, Kind::Device);

    let first = post(harness.addr(), "/api/pair", &[JSON], &body).await;
    assert_eq!(first.status, 200, "{first:?}");
    let paired = parse(&first);
    let key = paired["key"].as_str().expect("string key");
    assert!(
        key.len() == 64 && key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
        "{paired}"
    );
    assert_eq!(paired["kind"], "device");

    post(harness.addr(), "/api/pair", &[JSON], &body)
        .await
        .assert_json(401, r#"{"error":"unauthorized"}"#);

    let (_, node_key) = pair(&harness, Kind::Node).await;
    assert_ne!(node_key, key);
    harness.finish().await;
}

#[tokio::test]
async fn pairing_refuses_a_token_of_the_other_kind() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let auth = Auth::new(harness.pool.clone());
    let unauthorized = r#"{"error":"unauthorized"}"#;

    for (kind, other) in [(Kind::Node, Kind::Device), (Kind::Device, Kind::Node)] {
        let token = auth.issue(kind).await.expect("issue a pairing token");
        post(addr, "/api/pair", &[JSON], &pair_body(&token, other))
            .await
            .assert_json(401, unauthorized);
        let devices: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.devices")
            .fetch_one(&harness.pool)
            .await
            .expect("count devices");
        assert_eq!(
            devices,
            i64::from(kind == Kind::Device),
            "no key for {other:?}"
        );

        let response = post(addr, "/api/pair", &[JSON], &pair_body(&token, kind)).await;
        assert_eq!(response.status, 200, "{response:?}");
        assert_eq!(parse(&response)["kind"], kind.as_str());
        for replay in [kind, other] {
            post(addr, "/api/pair", &[JSON], &pair_body(&token, replay))
                .await
                .assert_json(401, unauthorized);
        }
    }
    harness.finish().await;
}

#[tokio::test]
async fn pairing_requests_are_strict() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let invalid = r#"{"error":"invalid"}"#;
    let zeros = "0".repeat(64);
    let unknown_token = pair_body(&zeros, Kind::Device);
    let unknown_token = unknown_token.as_str();
    let missing_kind = format!(r#"{{"token":"{zeros}"}}"#);
    let wrong_case = format!(r#"{{"token":"{zeros}","kind":"Device"}}"#);
    let unknown_kind = format!(r#"{{"token":"{zeros}","kind":"admin"}}"#);
    let null_kind = format!(r#"{{"token":"{zeros}","kind":null}}"#);
    let twice = format!(r#"{{"token":"{zeros}","kind":"node","kind":"device"}}"#);
    let unsupported = r#"{"error":"unsupported_media_type"}"#;

    for (headers, body, status, expected) in [
        (&[][..], unknown_token, 415, unsupported),
        (
            &["Content-Type: text/plain"][..],
            unknown_token,
            415,
            unsupported,
        ),
        (
            &["Content-Type: application/json-seq"][..],
            unknown_token,
            415,
            unsupported,
        ),
        (&[JSON, JSON][..], unknown_token, 415, unsupported),
        (&[JSON][..], "", 400, invalid),
        (&[JSON][..], "{}", 400, invalid),
        (
            &[JSON][..],
            r#"{"token":"a","kind":"device","extra":1}"#,
            400,
            invalid,
        ),
        (
            &[JSON][..],
            r#"{"token":"a","token":"b","kind":"device"}"#,
            400,
            invalid,
        ),
        (&[JSON][..], r#"{"token":1,"kind":"device"}"#, 400, invalid),
        (
            &[JSON][..],
            r#"{"token":"a","kind":"device"} {}"#,
            400,
            invalid,
        ),
        (&[JSON][..], r#"{"kind":"device"}"#, 400, invalid),
        (&[JSON][..], missing_kind.as_str(), 400, invalid),
        (&[JSON][..], wrong_case.as_str(), 400, invalid),
        (&[JSON][..], unknown_kind.as_str(), 400, invalid),
        (&[JSON][..], null_kind.as_str(), 400, invalid),
        (&[JSON][..], twice.as_str(), 400, invalid),
        (&[JSON][..], r#"{"token":"a","kind":1}"#, 400, invalid),
        (&[JSON][..], r#"["a"]"#, 400, invalid),
    ] {
        post(addr, "/api/pair", headers, body)
            .await
            .assert_json(status, expected);
    }
    post(addr, "/api/pair", &[JSON], unknown_token)
        .await
        .assert_json(401, r#"{"error":"unauthorized"}"#);
    post(
        addr,
        "/api/pair",
        &["Content-Type: application/json; charset=utf-8"],
        unknown_token,
    )
    .await
    .assert_json(401, r#"{"error":"unauthorized"}"#);

    // A declared oversized body is refused from the head alone; a chunked
    // one while it is read.
    let declared = format!(
        "Content-Length: {}",
        croffle_engine::http::MAX_JSON_BYTES + 1
    );
    support::request(addr, "POST", "/api/pair", &[JSON, &declared])
        .await
        .assert_json(413, r#"{"error":"payload_too_large"}"#);
    let chunked = format!(
        "POST /api/pair HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n{JSON}\r\n\
         Transfer-Encoding: chunked\r\n\r\n800\r\n{}\r\n0\r\n\r\n",
        " ".repeat(0x800)
    );
    support::send_raw(addr, chunked.as_bytes())
        .await
        .assert_json(413, r#"{"error":"payload_too_large"}"#);

    // Credentials never travel in URLs.
    post(addr, "/api/pair?token=x", &[JSON], unknown_token)
        .await
        .assert_json(400, invalid);
    let response = support::get(addr, "/api/pair").await;
    response.assert_json(405, r#"{"error":"method_not_allowed"}"#);
    assert_eq!(response.header("allow"), Some("POST"));

    harness.finish().await;
}

#[tokio::test]
async fn browsers_may_only_call_from_the_engines_own_origin() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let token = Auth::new(harness.pool.clone())
        .issue(Kind::Device)
        .await
        .expect("issue a pairing token");
    let body = pair_body(&token, Kind::Device);

    for origin in [
        "Origin: https://attacker.example.com",
        "Origin: null",
        "Origin: https://localhost",
        "Origin: http://localhost:1",
    ] {
        let response = post(addr, "/api/pair", &[JSON, origin], &body).await;
        response.assert_json(403, r#"{"error":"forbidden"}"#);
    }
    // The token survived the refused attempts.
    let response = post(
        addr,
        "/api/pair",
        &[JSON, "Origin: http://localhost"],
        &body,
    )
    .await;
    assert_eq!(response.status, 200, "{response:?}");
    assert!(
        !response.has_header_prefix("access-control-"),
        "{response:?}"
    );
    let key = parse(&response)["key"]
        .as_str()
        .expect("string key")
        .to_owned();

    let preflight = support::request(
        addr,
        "OPTIONS",
        "/api/pair",
        &[
            "Origin: https://attacker.example.com",
            "Access-Control-Request-Method: POST",
            "Access-Control-Request-Headers: authorization, content-type",
        ],
    )
    .await;
    preflight.assert_json(403, r#"{"error":"forbidden"}"#);

    let cross = support::request(
        addr,
        "GET",
        "/api/bots",
        &[&bearer(&key), "Origin: https://attacker.example.com"],
    )
    .await;
    cross.assert_json(403, r#"{"error":"forbidden"}"#);
    harness.finish().await;
}

/// The node routes keep the API's request policy; the node link refuses
/// every browser, even one from the engine's own origin.
#[tokio::test]
async fn node_routes_are_guarded() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let invalid = r#"{"error":"invalid"}"#;
    let forbidden = r#"{"error":"forbidden"}"#;
    let not_allowed = r#"{"error":"method_not_allowed"}"#;
    let own = "Origin: http://localhost";
    let cross = "Origin: https://attacker.example.com";

    for origin in [own, cross, "Origin: null"] {
        support::request(addr, "GET", "/node", &[origin])
            .await
            .assert_json(403, forbidden);
    }
    support::request(addr, "GET", "/node?key=x", &[])
        .await
        .assert_json(400, invalid);
    post(addr, "/node", &[JSON], "{}")
        .await
        .assert_json(413, r#"{"error":"payload_too_large"}"#);
    support::request(addr, "POST", "/node", &[])
        .await
        .assert_json(405, not_allowed);

    // App node/media routes, including the installed app's endpoints, are
    // gone rather than retained as authenticated HTTP compatibility paths.
    for target in [
        "/api/nodes",
        "/api/nodes/1/screen",
        "/api/browser/1",
        "/api/sessions/1/screenshots",
        "/api/nodes/1/scopes",
    ] {
        for method in ["GET", "POST"] {
            support::raw_request(addr, method, target, &[])
                .await
                .assert_json(404, r#"{"error":"not_found"}"#);
        }
    }

    harness.finish().await;
}

#[tokio::test]
async fn bots_need_an_active_device_key() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let unauthorized = r#"{"error":"unauthorized"}"#;

    for path in ["/api/bots", "/api/chat/tree"] {
        support::get(addr, path)
            .await
            .assert_json(401, unauthorized);
    }
    bots(addr, &"0".repeat(64))
        .await
        .assert_json(401, unauthorized);
    let (_, device_key) = pair(&harness, Kind::Device).await;
    for header in [
        format!("Authorization: bearer {device_key}"),
        format!("Authorization: Basic {device_key}"),
        format!("Authorization: Bearer  {device_key}"),
    ] {
        support::raw_request(addr, "GET", "/api/bots", &[&header])
            .await
            .assert_json(404, r#"{"error":"not_found"}"#);
    }
    let twice = bearer(&device_key);
    support::raw_request(addr, "GET", "/api/bots", &[&twice, &twice])
        .await
        .assert_json(404, r#"{"error":"not_found"}"#);
    support::request(addr, "GET", &format!("/api/bots?key={device_key}"), &[])
        .await
        .assert_json(404, r#"{"error":"not_found"}"#);

    let (_, node_key) = pair(&harness, Kind::Node).await;
    bots(addr, &node_key)
        .await
        .assert_json(403, r#"{"error":"forbidden"}"#);
    tree(addr, &node_key)
        .await
        .assert_json(403, r#"{"error":"forbidden"}"#);
    post(
        addr,
        "/api/bots",
        &[JSON, &bearer(&node_key)],
        r#"{"name":"x"}"#,
    )
    .await
    .assert_json(403, r#"{"error":"forbidden"}"#);

    harness.finish().await;
}

#[tokio::test]
async fn every_device_sees_the_same_roster() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let (first_id, first) = pair(&harness, Kind::Device).await;
    let (_, second) = pair(&harness, Kind::Device).await;

    for (a, b) in [(&first, &second), (&second, &first)] {
        let (roster, chats) = tokio::join!(bots(addr, a), tree(addr, b));
        roster.assert_json(200, "[]");
        assert_eq!(chats.status, 200);
        assert_eq!(
            parse(&chats),
            json!({"folders": [], "chats": [], "order": []})
        );
    }
    let counts: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM croffle.bots), \
                (SELECT count(*) FROM croffle.sessions), \
                (SELECT count(*) FROM croffle.events)",
    )
    .fetch_one(&harness.pool)
    .await
    .expect("fresh workspace counts");
    assert_eq!(counts, (0, 0, 0));

    let primary = support::create_bot(addr, &first, "Atlas").await;
    let initial = bots(addr, &second).await;
    assert_eq!(initial.status, 200, "{initial:?}");
    let roster = parse(&initial);
    let listed = roster.as_array().expect("a list of bots");
    assert_eq!(listed.len(), 1, "{roster}");
    for field in ["id", "session_id"] {
        assert!(
            listed[0][field].as_i64().is_some_and(|id| id > 0),
            "{roster}"
        );
    }
    assert_eq!(listed[0]["name"], "Atlas");
    assert_eq!(listed[0]["session_id"], primary);
    let chats = parse(&tree(addr, &first).await);
    assert_eq!(chats["chats"].as_array().expect("chats").len(), 1);
    assert_eq!(chats["chats"][0]["id"], primary);
    assert_eq!(chats["chats"][0]["bot_id"], listed[0]["id"]);
    assert_eq!(chats["chats"][0]["activity"], 0);
    let flag: Option<bool> = sqlx::query_scalar("SELECT is_default FROM croffle.bots")
        .fetch_one(&harness.pool)
        .await
        .expect("first bot");
    assert_eq!(flag, None);

    let created = post(
        addr,
        "/api/bots",
        &[JSON, &bearer(&second)],
        r#"{"name":"Research"}"#,
    )
    .await;
    assert_eq!(created.status, 201, "{created:?}");
    let session_id = parse(&created)["session_id"]
        .as_i64()
        .expect("numeric session id");

    let seen_by_first = parse(&bots(addr, &first).await);
    let seen_by_second = parse(&bots(addr, &second).await);
    assert_eq!(seen_by_first, seen_by_second);
    let listed = seen_by_first.as_array().expect("a list of bots");
    assert_eq!(listed.len(), 2, "{seen_by_first}");
    assert_eq!(listed[0], roster[0]);
    assert_eq!(listed[1]["name"], "Research");
    assert_eq!(listed[1]["session_id"], session_id);

    for (body, status, expected) in [
        (r#"{"name":""}"#, 400, r#"{"error":"invalid"}"#),
        (
            r#"{"name":"a","extra":true}"#,
            400,
            r#"{"error":"invalid"}"#,
        ),
        (r#"{}"#, 400, r#"{"error":"invalid"}"#),
    ] {
        post(addr, "/api/bots", &[JSON, &bearer(&first)], body)
            .await
            .assert_json(status, expected);
    }

    Auth::new(harness.pool.clone())
        .revoke(first_id)
        .await
        .expect("revoke the first device");
    bots(addr, &first)
        .await
        .assert_json(401, r#"{"error":"unauthorized"}"#);
    tree(addr, &first)
        .await
        .assert_json(401, r#"{"error":"unauthorized"}"#);
    post(
        addr,
        "/api/bots",
        &[JSON, &bearer(&first)],
        r#"{"name":"x"}"#,
    )
    .await
    .assert_json(401, r#"{"error":"unauthorized"}"#);
    assert_eq!(parse(&bots(addr, &second).await), seen_by_second);

    harness.finish().await;
}

#[tokio::test]
async fn a_legacy_default_keeps_its_primary_chat_and_history() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let (device, key) = pair(&harness, Kind::Device).await;
    let session_id = support::create_bot(addr, &key, "Renamed").await;
    let bot_id: i64 = sqlx::query_scalar("UPDATE croffle.bots SET is_default = true RETURNING id")
        .fetch_one(&harness.pool)
        .await
        .expect("legacy bot");
    let events = Events::new(harness.pool.clone());
    let message = events
        .append(
            device,
            v1::Event {
                kind: "user".into(),
                bot_id,
                session_id,
                text: "Earlier conversation".into(),
                ..v1::Event::default()
            },
        )
        .await
        .expect("legacy message");
    let history = events.page(0).await.expect("history");
    let expected = json!([{"id": bot_id, "name": "Renamed", "session_id": session_id}]);
    for _ in 0..2 {
        assert_eq!(parse(&bots(addr, &key).await), expected);
        let chats = parse(&tree(addr, &key).await);
        assert_eq!(chats["chats"][0]["id"], session_id);
        assert_eq!(chats["chats"][0]["last_message"]["cursor"], message.cursor);
        assert_eq!(chats["chats"][0]["last_message"]["text"], message.text);
    }
    assert_eq!(events.page(0).await.expect("history after reads"), history);
    support::create_bot(addr, &key, "New").await;
    let defaults: Vec<i64> = sqlx::query_scalar("SELECT id FROM croffle.bots WHERE is_default")
        .fetch_all(&harness.pool)
        .await
        .expect("legacy flag");
    assert_eq!(defaults, [bot_id]);
    harness.finish().await;
}

async fn devices(addr: SocketAddr, key: &str) -> RawResponse {
    support::request(addr, "GET", "/api/devices", &[&bearer(key)]).await
}

async fn revoke(addr: SocketAddr, key: &str, id: i64) -> RawResponse {
    post(
        addr,
        &format!("/api/devices/{id}/revoke"),
        &[JSON, &bearer(key)],
        "{}",
    )
    .await
}

/// Every field of a listed device.
const DEVICE_FIELDS: [&str; 8] = [
    "client",
    "hostname",
    "id",
    "kind",
    "last_connected_at",
    "last_ip",
    "name",
    "paired_at",
];

/// Checks the complete form of one listed device and returns its
/// `(id, kind)`.
fn identity(device: &Value) -> (i64, &str) {
    let fields = device.as_object().expect("device object");
    assert_eq!(
        fields.keys().map(String::as_str).collect::<BTreeSet<_>>(),
        BTreeSet::from(DEVICE_FIELDS),
        "{device}"
    );
    assert!(
        device["paired_at"].as_i64().is_some_and(|at| at > 0),
        "{device}"
    );
    assert!(
        device["last_connected_at"].is_null() || device["last_connected_at"].is_i64(),
        "{device}"
    );
    for field in ["last_ip", "client", "name", "hostname"] {
        assert!(
            device[field].is_null() || device[field].is_string(),
            "{device}"
        );
    }
    (
        device["id"].as_i64().expect("numeric id"),
        device["kind"].as_str().expect("string kind"),
    )
}

/// The `(id, kind)` of every device in a listing.
fn identities(listing: &Value) -> Vec<(i64, &str)> {
    listing
        .as_array()
        .expect("device array")
        .iter()
        .map(identity)
        .collect()
}

/// `GET /api/devices` as `key`, expected to succeed.
async fn listing(addr: SocketAddr, key: &str) -> Value {
    let response = devices(addr, key).await;
    assert_eq!(response.status, 200, "{response:?}");
    parse(&response)
}

/// Revokes `id` as `key`, expecting success answered with the ID alone.
async fn revoked(addr: SocketAddr, key: &str, id: i64) {
    revoke(addr, key, id)
        .await
        .assert_json(200, &format!(r#"{{"id":{id}}}"#));
}

/// Reads on an existing connection must not refresh its device metadata.
async fn connected_devices(client: &mut support::domain::Client) -> RawResponse {
    client
        .invoke(
            v1::RpcInvoke {
                method: v1::RpcMethod::DevicesList as i32,
                ..v1::RpcInvoke::default()
            },
            &[],
        )
        .await
}

async fn connected_revoked(client: &mut support::domain::Client, id: i64) {
    client
        .invoke(
            v1::RpcInvoke {
                method: v1::RpcMethod::DeviceRevoke as i32,
                target: id,
                ..v1::RpcInvoke::default()
            },
            &croffle_proto::encode_value(b"{}").expect("revocation body"),
        )
        .await
        .assert_json(200, &format!(r#"{{"id":{id}}}"#));
}

#[tokio::test]
async fn devices_list_and_revoke_each_other_in_the_app() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let unauthorized = r#"{"error":"unauthorized"}"#;
    let (first_id, first) = pair(&harness, Kind::Device).await;
    let (second_id, second) = pair(&harness, Kind::Device).await;
    let (node_id, node) = pair(&harness, Kind::Node).await;

    // Authenticate both before comparing what they see: opening each app
    // connection records that device's latest connection.
    let before = support::database_millis(&harness.pool).await;
    let mut first_app = support::domain::Client::open(addr, &first, &[])
        .await
        .expect("first device authenticated");
    let mut second_app =
        support::domain::Client::open(addr, &second, &["Origin: http://localhost"])
            .await
            .expect("own-origin device authenticated");
    let after = support::database_millis(&harness.pool).await;
    let response = connected_devices(&mut first_app).await;
    assert_eq!(response.status, 200, "{response:?}");
    let baseline = parse(&response);
    for device in baseline.as_array().expect("devices").iter().take(2) {
        let at = device["last_connected_at"]
            .as_i64()
            .expect("connection time");
        assert!((before..=after).contains(&at), "{device}");
        assert!(device["paired_at"].as_i64().expect("pairing time") <= at);
        assert_eq!(device["last_ip"], "127.0.0.1", "{device}");
        assert_eq!(device["client"], Value::Null, "{device}");
    }
    assert_eq!(baseline[2]["last_connected_at"], Value::Null);
    assert_eq!(
        identities(&parse(&response)),
        [
            (first_id, "device"),
            (second_id, "device"),
            (node_id, "node")
        ]
    );
    for key in [&first, &second, &node] {
        assert!(!response.body.contains(key.as_str()), "no key material");
    }
    // From the engine's own origin, as the app calls it. Calls on these
    // connections leave every listed detail unchanged.
    let own = connected_devices(&mut second_app).await;
    assert_eq!(own.status, 200, "{own:?}");
    assert_eq!(own.body, response.body, "{own:?}");

    // A revocation answers only the ID; repeating it succeeds alike.
    connected_revoked(&mut first_app, node_id).await;
    connected_revoked(&mut second_app, node_id).await;
    bots(addr, &node).await.assert_json(401, unauthorized);

    connected_revoked(&mut first_app, second_id).await;
    devices(addr, &second).await.assert_json(401, unauthorized);
    revoke(addr, &second, first_id)
        .await
        .assert_json(401, unauthorized);
    // Removed devices and nodes are not listed at all.
    let remaining = connected_devices(&mut first_app).await;
    assert_eq!(remaining.status, 200, "{remaining:?}");
    let listed = parse(&remaining);
    assert_eq!(identities(&listed), [(first_id, "device")]);
    assert_eq!(listed[0], baseline[0]);

    // A device may remove itself. Once revoked it receives only an empty
    // receipt, never the domain data returned to still-authorized callers.
    let receipt = first_app
        .invoke(
            v1::RpcInvoke {
                method: v1::RpcMethod::DeviceRevoke as i32,
                target: first_id,
                ..v1::RpcInvoke::default()
            },
            &croffle_proto::encode_value(b"{}").expect("revocation body"),
        )
        .await;
    assert!(receipt.is_rpc(), "{receipt:?}");
    assert_eq!(receipt.status, 200, "{receipt:?}");
    assert!(receipt.body.is_empty(), "{receipt:?}");
    assert!(receipt.bytes.is_empty(), "{receipt:?}");
    assert!(!receipt.browser, "{receipt:?}");
    devices(addr, &first).await.assert_json(401, unauthorized);
    first_app.finish().await;
    second_app.finish().await;
    harness.finish().await;
}

const CHROME_ON_MACOS: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) \
    AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const SAFARI_ON_IPHONE: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) \
    AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Mobile/15E148 Safari/604.1";
const FIREFOX_ON_LINUX: &str =
    "Mozilla/5.0 (X11; Linux x86_64; rv:133.0) Gecko/20100101 Firefox/133.0";

/// The headers of a pairing request that the trusted proxy forwards from
/// `client` with `user_agent`.
fn forwarded_with(client: IpAddr, user_agent: Option<&str>) -> Vec<String> {
    support::forwarded(client)
        .into_iter()
        .map(|(name, value)| format!("{name}: {value}"))
        .chain(user_agent.map(|agent| format!("User-Agent: {agent}")))
        .collect()
}

async fn pair_from(
    harness: &Harness,
    kind: Kind,
    client: IpAddr,
    user_agent: Option<&str>,
) -> (i64, String) {
    let headers = forwarded_with(client, user_agent);
    let headers: Vec<&str> = headers.iter().map(String::as_str).collect();
    pair_with(harness, kind, &headers).await
}

#[tokio::test]
async fn devices_list_where_and_with_what_they_paired() {
    let owned = Harness::behind_proxy().await;
    let (harness, addr) = (&owned, owned.addr());
    // Documentation addresses (RFC 5737, RFC 3849).
    let lan = IpAddr::from([198, 51, 100, 23]);
    let v6 = IpAddr::from([0x2001, 0xdb8, 0, 7, 0, 0, 0, 5]);
    let mapped = Ipv4Addr::new(203, 0, 113, 9);
    let start = support::database_millis(&harness.pool).await;
    let (chrome_id, chrome) = pair_from(harness, Kind::Device, lan, Some(CHROME_ON_MACOS)).await;
    let (safari_id, safari) = pair_from(harness, Kind::Device, v6, Some(SAFARI_ON_IPHONE)).await;
    let (curl_id, _) = pair_from(
        harness,
        Kind::Device,
        IpAddr::from(mapped.to_ipv6_mapped()),
        Some("curl/8.11.0"),
    )
    .await;
    let (bare_id, _) = pair_from(harness, Kind::Device, lan, None).await;
    let node_ip = IpAddr::from([203, 0, 113, 40]);
    let (node_id, _) = pair_from(harness, Kind::Node, node_ip, Some(FIREFOX_ON_LINUX)).await;
    let paired = support::database_millis(&harness.pool).await;

    // Forwarding without the proxy's proof pairs nothing.
    let token = Auth::new(harness.pool.clone())
        .issue(Kind::Device)
        .await
        .expect("issue a pairing token");
    let spoofed = format!("X-Forwarded-For: {lan}");
    post(
        addr,
        "/api/pair",
        &[JSON, &spoofed],
        &pair_body(&token, Kind::Device),
    )
    .await
    .assert_json(403, r#"{"error":"forbidden"}"#);

    // The app authenticates with its real forwarded upgrade headers.
    let headers = forwarded_with(lan, Some(CHROME_ON_MACOS));
    let headers: Vec<&str> = headers.iter().map(String::as_str).collect();
    let connecting = support::database_millis(&harness.pool).await;
    let mut app = support::domain::Client::open(addr, &chrome, &headers)
        .await
        .expect("Chrome authenticated through the proxy");
    let connected = support::database_millis(&harness.pool).await;
    let response = connected_devices(&mut app).await;
    assert_eq!(response.status, 200, "{response:?}");
    let listed = parse(&response);
    let at = listed[0]["last_connected_at"]
        .as_i64()
        .expect("authenticated connection time");
    assert!((connecting..=connected).contains(&at), "{listed}");
    assert!(paired <= at, "{listed}");
    assert_eq!(
        identities(&listed),
        [
            (chrome_id, "device"),
            (safari_id, "device"),
            (curl_id, "device"),
            (bare_id, "device"),
            (node_id, "node")
        ]
    );
    // The forwarded client, never the proxy, in canonical form; a coarse
    // client for recognized browsers on devices only. Chrome has connected;
    // every other device still has only its pairing details.
    let details: Vec<(Value, Value, Value)> = listed
        .as_array()
        .expect("device array")
        .iter()
        .map(|device| {
            let at = device["paired_at"].as_i64().expect("pairing time");
            assert!((start..=paired).contains(&at), "{device}");
            (
                device["last_ip"].clone(),
                device["client"].clone(),
                device["last_connected_at"].clone(),
            )
        })
        .collect();
    assert_eq!(
        details,
        [
            (
                Value::from("198.51.100.23"),
                Value::from("Chrome on macOS"),
                Value::from(at)
            ),
            (
                Value::from("2001:db8:0:7::5"),
                Value::from("Safari on iPhone"),
                Value::Null
            ),
            (Value::from("203.0.113.9"), Value::Null, Value::Null),
            (Value::from("198.51.100.23"), Value::Null, Value::Null),
            (Value::from("203.0.113.40"), Value::Null, Value::Null),
        ]
    );
    // The raw User-Agent is neither answered nor stored.
    for raw in ["Mozilla", "AppleWebKit", "131.0", "curl", "Firefox"] {
        assert!(!response.body.contains(raw), "{raw}: {}", response.body);
        let stored: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM croffle.devices d WHERE strpos(d::text, $1) > 0",
        )
        .bind(raw)
        .fetch_one(&harness.pool)
        .await
        .expect("scan device rows");
        assert_eq!(stored, 0, "{raw}");
    }

    // Reading again does not replace the connection's address, client or time.
    let repeated = connected_devices(&mut app).await;
    assert_eq!(repeated.status, 200, "{repeated:?}");
    assert_eq!(parse(&repeated), listed);

    // A revocation removes the device with its details; the others stay
    // as they were, including every connection timestamp.
    connected_revoked(&mut app, safari_id).await;
    connected_revoked(&mut app, safari_id).await;
    let mut remaining = listed.as_array().expect("device array").clone();
    remaining.remove(1);
    let response = connected_devices(&mut app).await;
    assert_eq!(response.status, 200, "{response:?}");
    assert_eq!(parse(&response), Value::Array(remaining));
    let traces: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.devices d \
         WHERE d.id = $1 OR strpos(d::text, '2001:db8:0:7::5') > 0 \
            OR strpos(d::text, 'Safari') > 0",
    )
    .bind(safari_id)
    .fetch_one(&harness.pool)
    .await
    .expect("scan device rows");
    assert_eq!(traces, 0, "nothing of the removed device is kept");
    devices(addr, &safari)
        .await
        .assert_json(401, r#"{"error":"unauthorized"}"#);
    app.finish().await;
    owned.finish().await;
}

#[tokio::test]
async fn device_routes_are_strict_and_refuse_nodes() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let invalid = r#"{"error":"invalid"}"#;
    let forbidden = r#"{"error":"forbidden"}"#;
    let unauthorized = r#"{"error":"unauthorized"}"#;
    let (device_id, device) = pair(&harness, Kind::Device).await;
    let (node_id, node) = pair(&harness, Kind::Node).await;
    let target = format!("/api/devices/{device_id}/revoke");

    // Nodes may neither list nor revoke, not even themselves.
    devices(addr, &node).await.assert_json(403, forbidden);
    for id in [device_id, node_id] {
        revoke(addr, &node, id).await.assert_json(403, forbidden);
    }
    support::get(addr, "/api/devices")
        .await
        .assert_json(401, unauthorized);
    devices(addr, &"0".repeat(64))
        .await
        .assert_json(401, unauthorized);
    post(addr, &target, &[JSON], "{}")
        .await
        .assert_json(401, unauthorized);

    // Browsers from other origins and credentials in URLs are refused.
    let cross = "Origin: https://attacker.example.com";
    support::request(addr, "GET", "/api/devices", &[&bearer(&device), cross])
        .await
        .assert_json(403, forbidden);
    post(addr, &target, &[JSON, &bearer(&device), cross], "{}")
        .await
        .assert_json(403, forbidden);
    support::raw_request(addr, "GET", &format!("/api/devices?key={device}"), &[])
        .await
        .assert_json(404, r#"{"error":"not_found"}"#);
    post(
        addr,
        &format!("{target}?x=1"),
        &[JSON, &bearer(&device)],
        "{}",
    )
    .await
    .assert_json(404, r#"{"error":"not_found"}"#);

    // Only the empty object is a revocation request.
    let auth = bearer(&device);
    for (headers, body, status, expected) in [
        (&[JSON, auth.as_str()][..], "", 400, invalid),
        (&[JSON, auth.as_str()][..], "[]", 400, invalid),
        (&[JSON, auth.as_str()][..], "null", 400, invalid),
        (&[JSON, auth.as_str()][..], r#"{"id":1}"#, 400, invalid),
        (&[JSON, auth.as_str()][..], "{} {}", 400, invalid),
    ] {
        post(addr, &target, headers, body)
            .await
            .assert_json(status, expected);
    }
    let oversized = json!({"padding": "a".repeat(croffle_engine::http::MAX_JSON_BYTES)});
    post(addr, &target, &[JSON, &auth], &oversized.to_string())
        .await
        .assert_json(413, r#"{"error":"payload_too_large"}"#);
    for id in ["0", "999999999"] {
        post(
            addr,
            &format!("/api/devices/{id}/revoke"),
            &[JSON, &auth],
            "{}",
        )
        .await
        .assert_json(400, invalid);
    }
    // Paths that cannot identify a typed RPC target remain absent HTTP.
    for id in ["x", "-1", "%31", "99999999999999999999"] {
        support::raw_request_with_body(
            addr,
            "POST",
            &format!("/api/devices/{id}/revoke"),
            &[JSON, &auth],
            "{}",
        )
        .await
        .assert_json(404, r#"{"error":"not_found"}"#);
    }

    support::raw_request(addr, "GET", &target, &[])
        .await
        .assert_json(404, r#"{"error":"not_found"}"#);
    support::raw_request(addr, "POST", "/api/devices", &[])
        .await
        .assert_json(404, r#"{"error":"not_found"}"#);

    // None of the refused requests revoked anything.
    assert_eq!(
        identities(&listing(addr, &device).await),
        [(device_id, "device"), (node_id, "node")]
    );
    harness.finish().await;
}

async fn invite_node(addr: SocketAddr, key: &str) -> RawResponse {
    post(addr, "/api/nodes/pair", &[JSON, &bearer(key)], "{}").await
}

/// Mints a node pairing token from the app and checks its form.
async fn node_token(addr: SocketAddr, key: &str) -> String {
    let response = invite_node(addr, key).await;
    assert_eq!(response.status, 200, "{response:?}");
    let body = parse(&response);
    let token = body["token"].as_str().expect("string token").to_owned();
    assert!(
        token.len() == 64
            && token
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
        "{body}"
    );
    assert_eq!(
        body.as_object().map(|fields| fields.len()),
        Some(1),
        "{body}"
    );
    token
}

async fn pairing_tokens(harness: &Harness) -> Vec<(Vec<u8>, String)> {
    sqlx::query_as("SELECT hash, kind FROM croffle.pairing_tokens")
        .fetch_all(&harness.pool)
        .await
        .expect("list pairing tokens")
}

#[tokio::test]
async fn devices_invite_nodes_with_single_use_node_tokens() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let unauthorized = r#"{"error":"unauthorized"}"#;
    let (_, device) = pair(&harness, Kind::Device).await;

    let token = node_token(addr, &device).await;
    // Only the digest is stored, and only as a node token.
    let stored = pairing_tokens(&harness).await;
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].1, "node");
    let raw = hex::decode(&token).expect("hex token");
    assert_ne!(stored[0].0, raw);
    assert_eq!(
        stored[0].0,
        <sha2::Sha256 as sha2::Digest>::digest(&raw).to_vec()
    );

    // The invite never pairs a device, and that attempt leaves it unused.
    post(addr, "/api/pair", &[JSON], &pair_body(&token, Kind::Device))
        .await
        .assert_json(401, unauthorized);
    let response = post(addr, "/api/pair", &[JSON], &pair_body(&token, Kind::Node)).await;
    assert_eq!(response.status, 200, "{response:?}");
    let paired = parse(&response);
    assert_eq!(paired["kind"], "node", "{paired}");
    let node = paired["key"].as_str().expect("string key");
    assert_ne!(node, token);
    for kind in [Kind::Node, Kind::Device] {
        post(addr, "/api/pair", &[JSON], &pair_body(&token, kind))
            .await
            .assert_json(401, unauthorized);
    }
    assert!(pairing_tokens(&harness).await.is_empty());

    // Each invite is a fresh token.
    let first = node_token(addr, &device).await;
    let second = node_token(addr, &device).await;
    assert_ne!(first, second);
    assert_ne!(first, token);
    harness.finish().await;
}

#[tokio::test]
async fn node_invites_need_an_active_device_and_are_bounded() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let invalid = r#"{"error":"invalid"}"#;
    let forbidden = r#"{"error":"forbidden"}"#;
    let unauthorized = r#"{"error":"unauthorized"}"#;
    let target = "/api/nodes/pair";
    let (_, device) = pair(&harness, Kind::Device).await;
    let (_, node) = pair(&harness, Kind::Node).await;
    let (revoked_id, revoked_key) = pair(&harness, Kind::Device).await;
    revoked(addr, &device, revoked_id).await;

    // Nodes, revoked devices, and missing or unknown keys mint nothing.
    invite_node(addr, &node).await.assert_json(403, forbidden);
    invite_node(addr, &revoked_key)
        .await
        .assert_json(401, unauthorized);
    invite_node(addr, &"0".repeat(64))
        .await
        .assert_json(401, unauthorized);
    post(addr, target, &[JSON], "{}")
        .await
        .assert_json(401, unauthorized);
    post(
        addr,
        target,
        &[
            JSON,
            &bearer(&device),
            "Origin: https://attacker.example.com",
        ],
        "{}",
    )
    .await
    .assert_json(403, forbidden);
    post(
        addr,
        &format!("{target}?x=1"),
        &[JSON, &bearer(&device)],
        "{}",
    )
    .await
    .assert_json(404, r#"{"error":"not_found"}"#);

    // Only the empty object is an invite request; a kind cannot be
    // chosen.
    let auth = bearer(&device);
    for (headers, body, status, expected) in [
        (&[JSON, auth.as_str()][..], "", 400, invalid),
        (&[JSON, auth.as_str()][..], "[]", 400, invalid),
        (&[JSON, auth.as_str()][..], "null", 400, invalid),
        (
            &[JSON, auth.as_str()][..],
            r#"{"kind":"device"}"#,
            400,
            invalid,
        ),
        (
            &[JSON, auth.as_str()][..],
            r#"{"kind":"node"}"#,
            400,
            invalid,
        ),
        (&[JSON, auth.as_str()][..], "{} {}", 400, invalid),
    ] {
        post(addr, target, headers, body)
            .await
            .assert_json(status, expected);
    }
    support::raw_request(addr, "GET", target, &[])
        .await
        .assert_json(404, r#"{"error":"not_found"}"#);
    assert!(pairing_tokens(&harness).await.is_empty());

    // At most MAX_NODE_INVITES unexpired node tokens exist at once.
    let max = usize::try_from(croffle_engine::auth::MAX_NODE_INVITES).expect("small bound");
    let mut tokens = Vec::new();
    for _ in 0..max {
        tokens.push(node_token(addr, &device).await);
    }
    invite_node(addr, &device)
        .await
        .assert_json(429, r#"{"error":"limited"}"#);
    assert_eq!(pairing_tokens(&harness).await.len(), max);

    // Redeeming one frees a slot; so does expiry.
    let response = post(
        addr,
        "/api/pair",
        &[JSON],
        &pair_body(&tokens[0], Kind::Node),
    )
    .await;
    assert_eq!(response.status, 200, "{response:?}");
    node_token(addr, &device).await;
    invite_node(addr, &device)
        .await
        .assert_json(429, r#"{"error":"limited"}"#);
    sqlx::query("UPDATE croffle.pairing_tokens SET expires_at = now() - interval '1 second'")
        .execute(&harness.pool)
        .await
        .expect("expire pairing tokens");
    let fresh = node_token(addr, &device).await;
    assert_eq!(pairing_tokens(&harness).await.len(), 1);
    // Expired invites no longer pair.
    post(
        addr,
        "/api/pair",
        &[JSON],
        &pair_body(&tokens[1], Kind::Node),
    )
    .await
    .assert_json(401, unauthorized);
    let response = post(addr, "/api/pair", &[JSON], &pair_body(&fresh, Kind::Node)).await;
    assert_eq!(response.status, 200, "{response:?}");
    harness.finish().await;
}

const LINKED: &str = "/api/nodes/linked";

/// `GET /api/nodes/linked` as `key`, expecting `device` with `node`.
async fn assert_linked(addr: SocketAddr, key: &str, device: i64, node: Option<i64>) {
    let node = node.map_or_else(|| "null".to_owned(), |node| node.to_string());
    support::request(addr, "GET", LINKED, &[&bearer(key)])
        .await
        .assert_json(
            200,
            &format!(r#"{{"device_id":{device},"node_id":{node}}}"#),
        );
}

async fn invite_linked(addr: SocketAddr, key: &str) -> RawResponse {
    post(addr, LINKED, &[JSON, &bearer(key)], "{}").await
}

/// Mints a linked node token as `key`, expected to succeed.
async fn linked_token(addr: SocketAddr, key: &str) -> String {
    let response = invite_linked(addr, key).await;
    assert_eq!(response.status, 200, "{response:?}");
    let body = parse(&response);
    let token = body["token"].as_str().expect("string token").to_owned();
    response.assert_json(200, &format!(r#"{{"token":"{token}"}}"#));
    token
}

async fn redeem_node(addr: SocketAddr, token: &str) -> RawResponse {
    post(addr, "/api/pair", &[JSON], &pair_body(token, Kind::Node)).await
}

/// Pairs a node with `token`, expected to succeed.
async fn paired_node(addr: SocketAddr, token: &str) -> (i64, String) {
    let response = redeem_node(addr, token).await;
    assert_eq!(response.status, 200, "{response:?}");
    let body = parse(&response);
    assert_eq!(body["kind"], "node", "{body}");
    (
        body["id"].as_i64().expect("numeric id"),
        body["key"].as_str().expect("string key").to_owned(),
    )
}

/// The ID and `linked_device_id` of every listed device and node, `None`
/// where the field is left out.
async fn links(addr: SocketAddr, key: &str) -> Vec<(i64, Option<Value>)> {
    listing(addr, key)
        .await
        .as_array()
        .expect("device array")
        .iter()
        .map(|row| {
            (
                row["id"].as_i64().expect("numeric id"),
                row.get("linked_device_id").cloned(),
            )
        })
        .collect()
}

#[tokio::test]
async fn a_device_pairs_only_one_linked_node() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let unauthorized = r#"{"error":"unauthorized"}"#;
    let (first_id, first) = pair(&harness, Kind::Device).await;
    let (second_id, second) = pair(&harness, Kind::Device).await;
    let (plain_id, _) = pair(&harness, Kind::Node).await;
    assert_linked(addr, &first, first_id, None).await;

    // The token pairs a node only, and once; a refused kind leaves it.
    let token = linked_token(addr, &first).await;
    post(addr, "/api/pair", &[JSON], &pair_body(&token, Kind::Device))
        .await
        .assert_json(401, unauthorized);
    assert_linked(addr, &first, first_id, None).await;
    let (node_id, _) = paired_node(addr, &token).await;
    redeem_node(addr, &token)
        .await
        .assert_json(401, unauthorized);

    // It belongs to the device that asked, which cannot get a second one.
    assert_linked(addr, &first, first_id, Some(node_id)).await;
    assert_linked(addr, &second, second_id, None).await;
    invite_linked(addr, &first)
        .await
        .assert_json(409, r#"{"error":"conflict"}"#);
    linked_token(addr, &second).await;
    assert_eq!(
        links(addr, &second).await,
        [
            (first_id, None),
            (second_id, None),
            (plain_id, None),
            (node_id, Some(Value::from(first_id)))
        ]
    );
    harness.finish().await;
}

/// One call as the desktop app 1.0.3 and 1.0.4 sends it: with every scope,
/// whatever the method.
async fn from_installed_app(
    addr: SocketAddr,
    key: &str,
    method: v1::RpcMethod,
    target: i64,
    body: Option<&Value>,
) -> RawResponse {
    with_scopes(addr, key, method, target, body, 31).await
}

async fn with_scopes(
    addr: SocketAddr,
    key: &str,
    method: v1::RpcMethod,
    target: i64,
    body: Option<&Value>,
    scopes: u32,
) -> RawResponse {
    let input = body.map_or_else(Vec::new, |body| {
        croffle_proto::encode_value(body.to_string().as_bytes()).expect("body")
    });
    let meta = v1::RpcInvoke {
        method: method as i32,
        target,
        scopes,
        ..Default::default()
    };
    support::domain::invoke(addr, key, meta, &input).await
}

/// Status, invite, bots, list, set scopes, and revoke, in the app's order.
#[tokio::test]
async fn installed_desktop_apps_can_set_up_this_computer_as_a_node() {
    use v1::RpcMethod::{
        BotsList, DeviceRevoke, LinkedNodeGet, LinkedNodeInvite, NodeSetScopes, NodesList,
    };

    let harness = Harness::start().await;
    let addr = harness.addr();
    let (device_id, key) = pair(&harness, Kind::Device).await;
    let call = async |method, target, body: Option<Value>| {
        from_installed_app(addr, &key, method, target, body.as_ref()).await
    };
    let linked = async |node: Option<i64>| {
        let response = call(LinkedNodeGet, 0, None).await;
        assert_eq!(response.status, 200, "{response:?}");
        assert_eq!(
            parse(&response),
            json!({"device_id": device_id, "node_id": node})
        );
    };
    post(
        addr,
        "/api/bots",
        &[JSON, &bearer(&key)],
        r#"{"name":"Helper"}"#,
    )
    .await;

    linked(None).await;
    let bots = call(BotsList, 0, None).await;
    assert_eq!(bots.status, 200, "{bots:?}");
    let bot = parse(&bots)[0]["id"].as_i64().expect("bot ID");

    let invite = call(LinkedNodeInvite, 0, Some(json!({}))).await;
    assert_eq!(invite.status, 200, "{invite:?}");
    let token = parse(&invite)["token"].as_str().expect("token").to_owned();
    let (node, node_key) = paired_node(addr, &token).await;
    linked(Some(node)).await;

    // The scopes sent along grant nothing; only the body of a grant does.
    let granted = async |scopes: u32, bot_ids: Value| {
        let response = call(NodesList, 0, None).await;
        assert_eq!(response.status, 200, "{response:?}");
        let nodes = parse(&response);
        assert_eq!(nodes[0]["id"], node);
        assert_eq!(nodes[0]["scopes"], scopes);
        assert_eq!(nodes[0]["bot_ids"], bot_ids);
        assert_eq!(nodes[0]["effective"], 0);
        assert_eq!(nodes[0]["online"], false);
    };
    granted(0, Value::Null).await;
    let setup = json!({"scopes": 31, "bot_ids": null});
    let set = call(NodeSetScopes, node, Some(setup)).await;
    assert_eq!(set.status, 200, "{set:?}");
    granted(31, Value::Null).await;
    let edit = json!({
        "scopes": 2, "bot_ids": [bot], "expected": {"scopes": 31, "bot_ids": null},
    });
    let set = call(NodeSetScopes, node, Some(edit.clone())).await;
    assert_eq!(set.status, 200, "{set:?}");
    granted(2, json!([bot])).await;
    call(NodeSetScopes, node, Some(edit))
        .await
        .assert_json(403, r#"{"error":"forbidden"}"#);

    // The node itself still may not do any of this.
    for (method, target, body) in [
        (LinkedNodeGet, 0, None),
        (BotsList, 0, None),
        (LinkedNodeInvite, 0, Some(json!({}))),
        (DeviceRevoke, node, Some(json!({}))),
    ] {
        let refused = from_installed_app(addr, &node_key, method, target, body.as_ref()).await;
        assert_eq!(refused.status, 403, "{method:?} {refused:?}");
    }

    let revoked = call(DeviceRevoke, node, Some(json!({}))).await;
    assert_eq!(revoked.status, 200, "{revoked:?}");
    linked(None).await;
    let again = call(LinkedNodeInvite, 0, Some(json!({}))).await;
    assert_eq!(again.status, 200, "{again:?}");
    harness.finish().await;
}

/// An older or expired invite pairs nothing, also after the linked node was
/// removed, and removing the node leaves its device paired.
#[tokio::test]
async fn old_linked_node_invites_never_pair_again() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let unauthorized = r#"{"error":"unauthorized"}"#;
    let (device_id, device) = pair(&harness, Kind::Device).await;
    let (_, other) = pair(&harness, Kind::Device).await;

    let replaced = linked_token(addr, &device).await;
    let used = linked_token(addr, &device).await;
    redeem_node(addr, &replaced)
        .await
        .assert_json(401, unauthorized);
    let (node_id, _) = paired_node(addr, &used).await;
    revoked(addr, &other, node_id).await;
    assert_linked(addr, &device, device_id, None).await;
    for token in [&replaced, &used] {
        redeem_node(addr, token)
            .await
            .assert_json(401, unauthorized);
    }

    let expired = linked_token(addr, &device).await;
    sqlx::query("UPDATE croffle.linked_node_invites SET expires_at = now() - interval '1 second'")
        .execute(&harness.pool)
        .await
        .expect("expire the invite");
    redeem_node(addr, &expired)
        .await
        .assert_json(401, unauthorized);
    assert_linked(addr, &device, device_id, None).await;

    let (again, _) = paired_node(addr, &linked_token(addr, &device).await).await;
    assert_ne!(again, node_id);
    assert_linked(addr, &device, device_id, Some(again)).await;
    harness.finish().await;
}

#[tokio::test]
async fn revoking_a_device_revokes_its_linked_node_and_invite() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let unauthorized = r#"{"error":"unauthorized"}"#;
    let (linked_id, linked) = pair(&harness, Kind::Device).await;
    let (inviting_id, inviting) = pair(&harness, Kind::Device).await;
    let (other_id, other) = pair(&harness, Kind::Device).await;
    let (plain_id, _) = pair(&harness, Kind::Node).await;
    let (node_id, node) = paired_node(addr, &linked_token(addr, &linked).await).await;
    let pending = linked_token(addr, &inviting).await;
    devices(addr, &node)
        .await
        .assert_json(403, r#"{"error":"forbidden"}"#);

    revoked(addr, &other, linked_id).await;
    devices(addr, &node).await.assert_json(401, unauthorized);
    // The node is known as removed, like one revoked by itself.
    revoked(addr, &other, node_id).await;

    revoked(addr, &other, inviting_id).await;
    redeem_node(addr, &pending)
        .await
        .assert_json(401, unauthorized);
    assert_eq!(
        identities(&listing(addr, &other).await),
        [(other_id, "device"), (plain_id, "node")]
    );
    harness.finish().await;
}

#[tokio::test]
async fn linked_node_routes_are_strict_and_need_an_active_device() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let invalid = r#"{"error":"invalid"}"#;
    let forbidden = r#"{"error":"forbidden"}"#;
    let unauthorized = r#"{"error":"unauthorized"}"#;
    let (device_id, device) = pair(&harness, Kind::Device).await;
    let (other_id, other) = pair(&harness, Kind::Device).await;
    let (_, plain) = pair(&harness, Kind::Node).await;
    let (_, linked) = paired_node(addr, &linked_token(addr, &other).await).await;

    // Nodes, linked ones included, and unknown or revoked keys get nothing.
    for (key, status, expected) in [
        (&plain, 403, forbidden),
        (&linked, 403, forbidden),
        (&"0".repeat(64), 401, unauthorized),
    ] {
        support::request(addr, "GET", LINKED, &[&bearer(key)])
            .await
            .assert_json(status, expected);
        invite_linked(addr, key).await.assert_json(status, expected);
    }
    revoked(addr, &device, other_id).await;
    support::request(addr, "GET", LINKED, &[&bearer(&other)])
        .await
        .assert_json(401, unauthorized);
    invite_linked(addr, &other)
        .await
        .assert_json(401, unauthorized);

    // Browsers from other origins and URL parameters are refused, and no
    // body names a device.
    let auth = bearer(&device);
    let cross = "Origin: https://attacker.example.com";
    support::request(addr, "GET", LINKED, &[&auth, cross])
        .await
        .assert_json(403, forbidden);
    post(addr, LINKED, &[JSON, &auth, cross], "{}")
        .await
        .assert_json(403, forbidden);
    support::raw_request(addr, "GET", &format!("{LINKED}?device_id=1"), &[&auth])
        .await
        .assert_json(404, r#"{"error":"not_found"}"#);
    let named = format!(r#"{{"device_id":{device_id}}}"#);
    for body in ["", "[]", "null", "{} {}", named.as_str()] {
        post(addr, LINKED, &[JSON, &auth], body)
            .await
            .assert_json(400, invalid);
    }
    let invites: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.linked_node_invites")
        .fetch_one(&harness.pool)
        .await
        .expect("count linked node invites");
    assert_eq!(invites, 0);

    // Ordinary invites and linked ones do not use up each other's limit.
    linked_token(addr, &device).await;
    for _ in 0..croffle_engine::auth::MAX_NODE_INVITES {
        node_token(addr, &device).await;
    }
    linked_token(addr, &device).await;
    harness.finish().await;
}
