//! JSON API: pairing over HTTP and the shared bot roster.

use std::net::SocketAddr;

use croffle_engine::auth::{Auth, Kind};
use serde_json::Value;

use crate::support::{self, Harness, RawResponse};

const JSON: &str = "Content-Type: application/json";

async fn post(addr: SocketAddr, target: &str, headers: &[&str], body: &str) -> RawResponse {
    support::request_with_body(addr, "POST", target, headers, body).await
}

fn parse(response: &RawResponse) -> Value {
    assert_eq!(
        response.header("content-type"),
        Some("application/json"),
        "{response:?}"
    );
    response.assert_security_headers();
    serde_json::from_str(&response.body).expect("JSON body")
}

/// Issues a token directly and pairs it through `POST /api/pair`.
async fn pair(harness: &Harness, kind: Kind) -> (i64, String) {
    let token = Auth::new(harness.pool.clone())
        .issue(kind)
        .await
        .expect("issue a pairing token");
    let response = post(
        harness.addr(),
        "/api/pair",
        &[JSON],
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
        "/api/bots",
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

    for target in ["/api/nodes", "/api/nodes/1/screen"] {
        support::request(addr, "GET", &format!("{target}?x=1"), &[])
            .await
            .assert_json(400, invalid);
        support::request(addr, "GET", target, &[cross])
            .await
            .assert_json(403, forbidden);
        support::request(addr, "POST", target, &[])
            .await
            .assert_json(405, not_allowed);
    }
    support::get(addr, "/api/nodes")
        .await
        .assert_json(401, r#"{"error":"unauthorized"}"#);

    let scopes = "/api/nodes/1/scopes";
    post(addr, scopes, &[JSON, cross], r#"{"scopes":1}"#)
        .await
        .assert_json(403, forbidden);
    post(addr, &format!("{scopes}?x=1"), &[JSON], r#"{"scopes":1}"#)
        .await
        .assert_json(400, invalid);
    let declared = format!(
        "Content-Length: {}",
        croffle_engine::http::MAX_JSON_BYTES + 1
    );
    support::request(addr, "POST", scopes, &[JSON, &declared])
        .await
        .assert_json(413, r#"{"error":"payload_too_large"}"#);
    post(addr, "/api/nodes/1/screen", &[JSON], "{}")
        .await
        .assert_json(413, r#"{"error":"payload_too_large"}"#);
    let response = support::get(addr, scopes).await;
    response.assert_json(405, not_allowed);
    assert_eq!(response.header("allow"), Some("POST"));

    harness.finish().await;
}

#[tokio::test]
async fn bots_need_an_active_device_key() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let unauthorized = r#"{"error":"unauthorized"}"#;

    support::get(addr, "/api/bots")
        .await
        .assert_json(401, unauthorized);
    bots(addr, &"0".repeat(64))
        .await
        .assert_json(401, unauthorized);
    let (_, device_key) = pair(&harness, Kind::Device).await;
    for header in [
        format!("Authorization: bearer {device_key}"),
        format!("Authorization: Basic {device_key}"),
        format!("Authorization: Bearer  {device_key}"),
    ] {
        support::request(addr, "GET", "/api/bots", &[&header])
            .await
            .assert_json(401, unauthorized);
    }
    let twice = bearer(&device_key);
    support::request(addr, "GET", "/api/bots", &[&twice, &twice])
        .await
        .assert_json(401, unauthorized);
    support::request(addr, "GET", &format!("/api/bots?key={device_key}"), &[])
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);

    let (_, node_key) = pair(&harness, Kind::Node).await;
    bots(addr, &node_key)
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

    let initial = bots(addr, &first).await;
    assert_eq!(initial.status, 200, "{initial:?}");
    let roster = parse(&initial);
    let listed = roster.as_array().expect("a list of bots");
    assert_eq!(listed.len(), 1, "one default bot: {roster}");
    for field in ["id", "session_id"] {
        assert!(
            listed[0][field].as_i64().is_some_and(|id| id > 0),
            "{roster}"
        );
    }
    assert!(listed[0]["name"].is_string(), "{roster}");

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

fn listed(id: i64, kind: &str, revoked: bool) -> String {
    format!(r#"{{"id":{id},"kind":"{kind}","revoked":{revoked}}}"#)
}

#[tokio::test]
async fn devices_list_and_revoke_each_other_in_the_app() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let unauthorized = r#"{"error":"unauthorized"}"#;
    let (first_id, first) = pair(&harness, Kind::Device).await;
    let (second_id, second) = pair(&harness, Kind::Device).await;
    let (node_id, node) = pair(&harness, Kind::Node).await;

    let response = devices(addr, &first).await;
    assert_eq!(response.status, 200, "{response:?}");
    parse(&response);
    assert_eq!(
        response.body,
        format!(
            "[{},{},{}]",
            listed(first_id, "device", false),
            listed(second_id, "device", false),
            listed(node_id, "node", false)
        )
    );
    for key in [&first, &second, &node] {
        assert!(!response.body.contains(key.as_str()), "no key material");
    }
    // From the engine's own origin, as the app calls it.
    let own = support::request(
        addr,
        "GET",
        "/api/devices",
        &[&bearer(&second), "Origin: http://localhost"],
    )
    .await;
    assert_eq!(own.body, response.body, "{own:?}");

    let revoked_node = revoke(addr, &first, node_id).await;
    revoked_node.assert_json(200, &listed(node_id, "node", true));
    revoke(addr, &second, node_id)
        .await
        .assert_json(200, &listed(node_id, "node", true));
    bots(addr, &node).await.assert_json(401, unauthorized);

    revoke(addr, &first, second_id)
        .await
        .assert_json(200, &listed(second_id, "device", true));
    devices(addr, &second).await.assert_json(401, unauthorized);
    revoke(addr, &second, first_id)
        .await
        .assert_json(401, unauthorized);
    assert_eq!(
        parse(&devices(addr, &first).await),
        serde_json::from_str::<Value>(&format!(
            "[{},{},{}]",
            listed(first_id, "device", false),
            listed(second_id, "device", true),
            listed(node_id, "node", true)
        ))
        .expect("expected JSON")
    );

    // A device may remove itself; its key stops working at once.
    revoke(addr, &first, first_id)
        .await
        .assert_json(200, &listed(first_id, "device", true));
    devices(addr, &first).await.assert_json(401, unauthorized);
    harness.finish().await;
}

#[tokio::test]
async fn device_routes_are_strict_and_refuse_nodes() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let invalid = r#"{"error":"invalid"}"#;
    let forbidden = r#"{"error":"forbidden"}"#;
    let unauthorized = r#"{"error":"unauthorized"}"#;
    let not_allowed = r#"{"error":"method_not_allowed"}"#;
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
    support::request(addr, "GET", &format!("/api/devices?key={device}"), &[])
        .await
        .assert_json(400, invalid);
    post(
        addr,
        &format!("{target}?x=1"),
        &[JSON, &bearer(&device)],
        "{}",
    )
    .await
    .assert_json(400, invalid);

    // Only the empty JSON object is a revocation request.
    let auth = bearer(&device);
    for (headers, body, status, expected) in [
        (
            &[auth.as_str()][..],
            "{}",
            415,
            r#"{"error":"unsupported_media_type"}"#,
        ),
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
    let declared = format!(
        "Content-Length: {}",
        croffle_engine::http::MAX_JSON_BYTES + 1
    );
    support::request(addr, "POST", &target, &[JSON, &auth, &declared])
        .await
        .assert_json(413, r#"{"error":"payload_too_large"}"#);
    for id in ["0", "999999999", "99999999999999999999"] {
        post(
            addr,
            &format!("/api/devices/{id}/revoke"),
            &[JSON, &auth],
            "{}",
        )
        .await
        .assert_json(400, invalid);
    }
    // Only decimal IDs take a body at all.
    for id in ["x", "-1", "%31"] {
        post(
            addr,
            &format!("/api/devices/{id}/revoke"),
            &[JSON, &auth],
            "{}",
        )
        .await
        .assert_json(413, r#"{"error":"payload_too_large"}"#);
    }

    let response = support::get(addr, &target).await;
    response.assert_json(405, not_allowed);
    assert_eq!(response.header("allow"), Some("POST"));
    let response = support::request(addr, "POST", "/api/devices", &[]).await;
    response.assert_json(405, not_allowed);
    assert_eq!(response.header("allow"), Some("GET,HEAD"));

    // None of the refused requests revoked anything.
    devices(addr, &device).await.assert_json(
        200,
        &format!(
            "[{},{}]",
            listed(device_id, "device", false),
            listed(node_id, "node", false)
        ),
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
    let (revoked_id, revoked) = pair(&harness, Kind::Device).await;
    revoke(addr, &device, revoked_id)
        .await
        .assert_json(200, &listed(revoked_id, "device", true));

    // Nodes, revoked devices, and missing or unknown keys mint nothing.
    invite_node(addr, &node).await.assert_json(403, forbidden);
    invite_node(addr, &revoked)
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
    .assert_json(400, invalid);

    // Only the empty JSON object is an invite request; a kind cannot be
    // chosen.
    let auth = bearer(&device);
    for (headers, body, status, expected) in [
        (
            &[auth.as_str()][..],
            "{}",
            415,
            r#"{"error":"unsupported_media_type"}"#,
        ),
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
    let response = support::get(addr, target).await;
    response.assert_json(405, r#"{"error":"method_not_allowed"}"#);
    assert_eq!(response.header("allow"), Some("POST"));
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
