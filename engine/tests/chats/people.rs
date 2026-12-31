//! Independent accounts over real loopback RPC. The host test speaks the
//! room protocol directly; the conversation runs two migrated engines with
//! separate device keys, profiles, bot memories and fake Codex CLIs.

use std::net::SocketAddr;
use std::time::Duration;

use croffle_engine::ai::{self, Ai};
use croffle_engine::auth::Kind;
use croffle_engine::http::{self, AppState};
use croffle_engine::ingress::IngressPolicy;
use croffle_engine::{people, secrets};
use croffle_proto::v1::{RpcInvoke, RpcMethod};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::fakes::{self, Fakes, TOKEN_A};
use crate::support::invitations;
use crate::support::mcp::pair;
use crate::support::{self, Harness, RawResponse, TestDb, TestServer};

mod conversation;
mod removal;

const PEOPLE: &str = "/api/people";
const EXCHANGE: &str = "/api/people/exchange";
const NOTICES: &str = "/api/people/pending";

async fn post(addr: SocketAddr, path: &str, auth: &str, body: &Value) -> RawResponse {
    let body = body.to_string();
    let authorization = format!("Authorization: {auth}");
    if path == EXCHANGE {
        // Peer exchange remains HTTP. Its loopback check needs exactly one
        // Host.
        return support::raw_request_with_body(
            addr,
            "POST",
            path,
            &[&authorization, "Content-Type: application/json"],
            &body,
        )
        .await;
    }
    let host = format!("Host: {addr}");
    support::request_with_body(
        addr,
        "POST",
        path,
        &[&host, &authorization, "Content-Type: application/json"],
        &body,
    )
    .await
}

fn parsed(response: RawResponse, status: u16) -> Value {
    assert_eq!(response.status, status, "{}", response.body);
    serde_json::from_str(&response.body).expect("JSON response")
}

fn refused(response: RawResponse) {
    assert!((400..500).contains(&response.status), "{response:?}");
}

struct Owner {
    harness: Harness,
    auth: String,
    id: String,
}

impl Owner {
    async fn new(harness: Harness, name: &str) -> Self {
        let (_, key) = pair(&harness, Kind::Device).await;
        let auth = format!("Bearer {key}");
        let addr = harness.addr();
        let response = post(addr, PEOPLE, &auth, &json!({"op":"profile", "name":name})).await;
        let profile = parsed(response, 200);
        assert_eq!(profile["name"], name);
        let id = profile["id"].as_str().expect("account ID").to_owned();
        Self { harness, auth, id }
    }

    async fn get(&self, path: &str) -> Value {
        let header = format!("Authorization: {}", self.auth);
        parsed(
            support::request(self.harness.addr(), "GET", path, &[&header]).await,
            200,
        )
    }

    async fn change(&self, body: Value) -> Value {
        parsed(
            post(self.harness.addr(), PEOPLE, &self.auth, &body).await,
            200,
        )
    }

    async fn deny(&self, body: Value) {
        refused(post(self.harness.addr(), PEOPLE, &self.auth, &body).await);
    }

    /// Nothing makes a new room of invitation codes or a new member of one.
    async fn deny_admission(&self, room: &Value) {
        let addr = self.harness.addr();
        let key = "ef".repeat(32);
        for body in [
            json!({"op":"create", "title":"New", "bot_id":null, "allow_bots":false}),
            json!({"op":"invite", "room":room}),
            json!({"op":"join", "code":format!("http://{addr}/#room={}&key={key}",
                "ef".repeat(16)), "bot_id":null, "allow_bots":false}),
        ] {
            self.deny(body).await;
        }
    }
}

#[tokio::test]
async fn a_room_key_is_not_a_device_and_cannot_speak_for_another_member() {
    let host = Owner::new(Harness::start().await, "Alice").await;
    let addr = host.harness.addr();
    let profile = host.change(json!({"op":"profile", "name":"Ali"})).await;
    assert_eq!(profile["id"], host.id);
    let pool = &host.harness.pool;
    let me = invitations::member(&host.id, "Ali", None, false);
    let alone = invitations::lobby("Nobody came", std::slice::from_ref(&me));
    invitations::hosted(pool, pool, &alone, None).await;
    host.deny(json!({"op":"start", "room":alone["id"]})).await;
    let token = "ab".repeat(32);
    let member = "cd".repeat(16);
    let lobby = invitations::lobby(
        "Visitors",
        &[me, invitations::member(&member, "Bo", None, false)],
    );
    invitations::hosted(pool, pool, &lobby, None).await;
    invitations::admitted(pool, &lobby, &member, &token).await;
    let room = &lobby["id"];
    host.deny_admission(room).await;
    // An invitation that an earlier release gave out lets nobody in.
    let unused = "ba".repeat(32);
    sqlx::query("INSERT INTO croffle.people_invites (room, token_hash) VALUES ($1, $2)")
        .bind(invitations::text(room))
        .bind(Sha256::digest(unused.as_bytes()).as_slice())
        .execute(pool)
        .await
        .expect("unused invitation");
    let invite = format!("Croffle-Invite {unused}");
    let join = json!({
        "op":"join", "room":room, "key_hash":hex::encode(Sha256::digest("ef".repeat(32))),
        "member":{"id":"ef".repeat(16), "name":"Cy", "bot":null, "allow_bots":false}
    });
    refused(post(addr, EXCHANGE, &invite, &join).await);
    refused(post(addr, EXCHANGE, &format!("Croffle-Room {token}"), &join).await);

    let room_auth = format!("Croffle-Room {token}");
    let (_, node) = pair(&host.harness, Kind::Node).await;
    let pull = json!({"op":"pull", "room":room});
    for unrelated in [&host.auth, &invite] {
        refused(post(addr, EXCHANGE, unrelated, &pull).await);
    }
    for method in [
        RpcMethod::PeopleGet,
        RpcMethod::PeoplePending,
        RpcMethod::DevicesList,
    ] {
        for key in [token.as_str(), node.as_str(), ""] {
            refused(
                support::domain::invoke(
                    addr,
                    key,
                    RpcInvoke {
                        method: method as i32,
                        ..Default::default()
                    },
                    &[],
                )
                .await,
            );
        }
    }
    let start = json!({"op":"start", "room":room});
    refused(
        support::domain::invoke(
            addr,
            &token,
            RpcInvoke {
                method: RpcMethod::PeopleChange as i32,
                ..Default::default()
            },
            &croffle_proto::encode_value(start.to_string().as_bytes()).expect("start value"),
        )
        .await,
    );
    let mut send = json!({"op":"post", "room":room, "message":{
        "id":"12".repeat(16), "author":member, "kind":"message", "text":"Hello!",
        "via_bot":false, "target":null, "reply_to":null
    }});
    refused(post(addr, EXCHANGE, &room_auth, &send).await);
    host.change(start).await;
    host.deny(
        json!({"op":"send", "room":room, "target":member, "text":"Any bot?", "via_bot":false}),
    )
    .await;
    let mut forged = send.clone();
    forged["message"]["author"] = json!(host.id);
    refused(post(addr, EXCHANGE, &room_auth, &forged).await);
    for _ in 0..2 {
        let timeline = parsed(post(addr, EXCHANGE, &room_auth, &send).await, 200);
        assert_eq!(timeline["messages"], json!([send["message"]]));
    }
    // A repeated post keeps its first time. The exchange cannot carry a
    // quote, so the host refuses one instead of dropping it.
    let listing = host.get(PEOPLE).await;
    let local = &listing["rooms"][0];
    let [time] = local["sent_at"].as_array().expect("times").as_slice() else {
        panic!("one time for the one post")
    };
    assert!(time.as_i64().expect("Unix milliseconds") > 0);
    assert_eq!(local["replies"], false);
    host.deny(
        json!({"op":"send", "room":room, "target":null, "text":"Hi", "via_bot":false,
                     "quote":send["message"]["id"]}),
    )
    .await;
    send["message"]["text"] = json!("Changed");
    refused(post(addr, EXCHANGE, &room_auth, &send).await);
    host.change(json!({"op":"close", "room":room})).await;
    send["message"]["id"] = json!("34".repeat(16));
    refused(post(addr, EXCHANGE, &room_auth, &send).await);
    let closed = parsed(post(addr, EXCHANGE, &room_auth, &pull).await, 200);
    assert_eq!(closed["status"], "closed");
    assert_eq!(closed["messages"][0]["text"], "Hello!");
    assert!(!host.get(PEOPLE).await.to_string().contains(&token));
    fakes::assert_no_secret(&host.harness.pool, &[], &[&token]).await;
    host.harness.finish().await;
}

/// The guest seals its room credential with a process-wide key. As in the
/// channel tests, keep initialization out of tests expecting no engine key.
#[tokio::test]
async fn two_engines_share_only_room_messages_and_reviewed_answers() {
    const CHILD: &str = "CROFFLE_TEST_PEOPLE";
    if std::env::var_os(CHILD).is_some() {
        return conversation::run().await;
    }
    let place = tempfile::tempdir().expect("temporary directory");
    let (_, module) = module_path!().split_once("::").expect("crate prefix");
    let test = format!("{module}::two_engines_share_only_room_messages_and_reviewed_answers");
    let mut command = tokio::process::Command::new(std::env::current_exe().expect("test binary"));
    command
        .args([test.as_str(), "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, "1")
        .env(ai::HOME, place.path().join("ai"))
        .env(secrets::KEY_VAR, invitations::ROOT)
        .kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(120), command.output())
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
