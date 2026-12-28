//! Account management over one listener, including operator-issued links
//! for the original workspace and invitations issued in the app.

use std::net::SocketAddr;

use croffle_engine::ai::Ai;
use croffle_engine::auth::{Auth, Kind};
use croffle_engine::db;
use croffle_engine::http::{self, AppState};
use croffle_engine::ingress::IngressPolicy;
use serde_json::{Value, json};
use sqlx::AssertSqlSafe;

use crate::binary::device_token;
use crate::fakes::Fakes;
use crate::mcp::pair;
use crate::support::{self, Harness, RawResponse, TestDb, TestServer};

mod bot_import;
mod owner;
mod social;

pub(super) const ACCOUNTS: &str = "/api/accounts";
const SOCIAL: &str = "/api/social";
const PEOPLE: &str = "/api/people";
const JSON: &str = "Content-Type: application/json";

/// Each installation gets its own AI home, including all member profiles.
pub(super) async fn serve(pool: &sqlx::PgPool, fakes: &Fakes) -> TestServer {
    let ai = Ai::new(fakes.home()).with_bins(fakes.codex(), fakes.claude());
    let state = AppState::with_ai(pool.clone(), ai);
    TestServer::serve(http::router(state), IngressPolicy::default()).await
}

pub(super) async fn start() -> (Harness, Fakes) {
    let db = TestDb::create().await;
    let pool = db.pool().await;
    db::migrate(&pool).await.expect("migrate control database");
    let fakes = Fakes::new();
    let server = serve(&pool, &fakes).await;
    (Harness { db, pool, server }, fakes)
}

pub(super) async fn finish(harness: Harness) {
    harness.server.stop().await;
    finish_databases(harness.db, harness.pool).await;
}

/// Drop only this test's member databases and their directory after shutdown.
pub(super) async fn finish_databases(db: TestDb, pool: sqlx::PgPool) {
    let drops: Vec<String> = sqlx::query_scalar(
        "SELECT format('DROP DATABASE IF EXISTS %I WITH (FORCE)', 'croffle_user_' || id) \
         FROM croffle.users WHERE NOT is_primary",
    )
    .fetch_all(&pool)
    .await
    .expect("list member databases");
    for statement in drops {
        sqlx::raw_sql(AssertSqlSafe(statement))
            .execute(&pool)
            .await
            .expect("drop member database");
    }
    pool.close().await;
    db.drop_database().await;
}

pub(super) fn parsed(response: RawResponse, expected: u16) -> Value {
    assert_eq!(response.status, expected);
    response.assert_security_headers();
    serde_json::from_str(&response.body).expect("JSON response")
}

async fn pairing(addr: SocketAddr, body: &Value) -> RawResponse {
    support::request_with_body(addr, "POST", "/api/pair", &[JSON], &body.to_string()).await
}

pub(super) async fn redeem(addr: SocketAddr, token: &Value, kind: &str) -> RawResponse {
    pairing(addr, &json!({"kind":kind, "token":token})).await
}

pub(super) async fn onboard(
    addr: SocketAddr,
    token: &Value,
    username: &str,
    name: &str,
) -> RawResponse {
    pairing(
        addr,
        &json!({"kind":"device", "token":token, "username":username, "name":name}),
    )
    .await
}

pub(super) struct Device {
    pub(super) addr: SocketAddr,
    pub(super) key: String,
    pub(super) number: i64,
    pub(super) user: String,
}

impl Device {
    pub(super) async fn authenticated(addr: SocketAddr, number: i64, key: String) -> Self {
        let header = format!("Authorization: Bearer {key}");
        let snapshot = parsed(
            support::request(addr, "GET", ACCOUNTS, &[&header]).await,
            200,
        );
        let user = snapshot["me"]["id"]
            .as_str()
            .expect("account ID")
            .to_owned();
        Self {
            addr,
            key,
            number,
            user,
        }
    }

    pub(super) async fn owner(harness: &Harness) -> Self {
        let (number, key) = pair(harness, Kind::Device).await;
        Self::authenticated(harness.addr(), number, key).await
    }

    pub(super) async fn from_pairing(addr: SocketAddr, response: RawResponse) -> Self {
        let body = parsed(response, 200);
        assert_eq!(body["kind"], "device");
        let number = body["id"].as_i64().expect("device ID");
        let key = body["key"].as_str().expect("device key").to_owned();
        Self::authenticated(addr, number, key).await
    }

    pub(super) async fn join(&self, link: &Value) -> Self {
        Self::from_pairing(self.addr, redeem(self.addr, &link["token"], "device").await).await
    }

    async fn invitation(&self) -> Value {
        self.post(ACCOUNTS, &json!({"op":"invite"})).await
    }

    pub(super) async fn invite(&self, username: &str) -> Self {
        let link = self.invitation().await;
        let response = onboard(self.addr, &link["token"], username, username).await;
        Self::from_pairing(self.addr, response).await
    }

    pub(super) async fn read(&self, path: &str) -> RawResponse {
        let header = format!("Authorization: Bearer {}", self.key);
        support::request(self.addr, "GET", path, &[&header]).await
    }

    pub(super) async fn get(&self, path: &str) -> Value {
        parsed(self.read(path).await, 200)
    }

    pub(super) async fn write(&self, path: &str, body: &Value) -> RawResponse {
        let header = format!("Authorization: Bearer {}", self.key);
        support::request_with_body(self.addr, "POST", path, &[JSON, &header], &body.to_string())
            .await
    }

    pub(super) async fn post(&self, path: &str, body: &Value) -> Value {
        parsed(self.write(path, body).await, 200)
    }

    async fn deny(&self, path: &str, body: &Value) {
        let status = self.write(path, body).await.status;
        assert!((400..500).contains(&status), "{path}: got {status}");
    }

    pub(super) async fn bot(&self, name: &str) -> Value {
        parsed(self.write("/api/bots", &json!({"name":name})).await, 201)
    }
}

#[tokio::test]
async fn each_account_starts_empty_and_pairing_preserves_its_own_bot() {
    let (harness, _home) = start().await;
    let addr = harness.addr();
    let token = device_token(&harness.db).await;
    let owner = Device::from_pairing(addr, onboard(addr, &token, "alice", "Alice").await).await;
    let member = owner.invite("bob").await;

    for (device, name) in [(&owner, "Sketches"), (&member, "Recipes")] {
        assert_eq!(device.get("/api/bots").await, json!([]));
        assert_eq!(device.get("/api/chat/tree").await["chats"], json!([]));

        let created = device.bot(name).await;
        let roster = device.get("/api/bots").await;
        assert_eq!(roster.as_array().expect("bots").len(), 1);
        assert_eq!(roster[0]["name"], name);
        assert_eq!(roster[0]["session_id"], created["session_id"]);
        let second = device
            .join(&device.post(ACCOUNTS, &json!({"op":"pair"})).await)
            .await;
        assert_eq!(second.get("/api/bots").await, roster);
        let tree = second.get("/api/chat/tree").await;
        assert_eq!(tree["chats"].as_array().expect("chats").len(), 1);
        assert_eq!(tree["chats"][0]["id"], created["session_id"]);
    }
    finish(harness).await;
}

#[tokio::test]
async fn an_existing_profile_and_room_belong_to_the_already_paired_owner() {
    let db = TestDb::create().await;
    let pool = db.pool().await;
    db::migrator()
        .run_to(84, &pool)
        .await
        .expect("last migration with optional profiles");
    let user = "ac".repeat(16);
    let key = "de".repeat(32);
    let device = sqlx::query_scalar(
        "INSERT INTO croffle.devices (kind, key_hash) \
         VALUES ('device', sha256(decode($1, 'hex'))) RETURNING id",
    )
    .bind(&key)
    .fetch_one(&pool)
    .await
    .expect("legacy device");
    sqlx::query("INSERT INTO croffle.people_profile (id, name) VALUES ($1, 'Alice')")
        .bind(&user)
        .execute(&pool)
        .await
        .expect("legacy profile");
    let timeline = json!({
        "id":"ab".repeat(16), "title":"Trip", "status":"open", "host":user,
        "members":[{"id":user, "name":"Alice", "bot":null, "allow_bots":false}], "messages":[]
    });
    sqlx::query("INSERT INTO croffle.people_rooms (id, me, timeline) VALUES ($1, $2, $3)")
        .bind(timeline["id"].as_str().expect("room ID"))
        .bind(&user)
        .bind(&timeline)
        .execute(&pool)
        .await
        .expect("legacy independent room");
    db::migrate(&pool).await.expect("upgrade to accounts");
    let server = TestServer::start(pool.clone()).await;
    let alice = Device::authenticated(server.addr(), device, key).await;
    assert_eq!(alice.user, user);
    let snapshot = alice.get(ACCOUNTS).await;
    assert_eq!(snapshot["me"]["name"], "Alice");
    assert_eq!(snapshot["me"]["role"], "owner");
    assert_eq!(snapshot["members"], json!([snapshot["me"]]));
    let people = alice.get(PEOPLE).await;
    assert_eq!(people["profile"]["id"], user);
    assert_eq!(people["rooms"][0]["room"], timeline);
    let tree = alice.get("/api/chat/tree").await;
    let id = tree["rooms"][0]["id"].as_i64().expect("backfilled room ID");
    assert_eq!(tree["rooms"], json!([{"id":id,"room_id":timeline["id"]}]));
    assert_eq!(tree["order"], json!([{"kind":"room","id":id}]));
    let token = device_token(&db).await;
    let extra = Device::from_pairing(alice.addr, redeem(alice.addr, &token, "device").await).await;
    assert_ne!(extra.number, alice.number);
    assert_eq!(extra.get(ACCOUNTS).await["me"], snapshot["me"]);
    Harness { db, pool, server }.finish().await;
}

#[tokio::test]
async fn invitations_are_single_use_and_authority_follows_the_role_not_the_database() {
    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let (_, node) = pair(&harness, Kind::Node).await;
    for path in [ACCOUNTS, SOCIAL] {
        assert_eq!(support::get(owner.addr, path).await.status, 401);
        let header = format!("Authorization: Bearer {node}");
        let response = support::request(owner.addr, "GET", path, &[&header]).await;
        assert_eq!(response.status, 403);
    }
    assert_eq!(owner.get(PEOPLE).await["profile"]["id"], owner.user);
    let invite = json!({"op":"invite"});
    let header = format!("Authorization: Bearer {node}");
    for (headers, expected) in [(&[JSON][..], 401), (&[JSON, &header][..], 403)] {
        let response =
            support::request_with_body(owner.addr, "POST", ACCOUNTS, headers, &invite.to_string())
                .await;
        assert_eq!(response.status, expected);
    }
    let link = owner.invitation().await;
    assert_eq!(link.as_object().expect("invitation").len(), 1);
    let token = &link["token"];
    let secret = token.as_str().expect("token");
    assert_eq!(secret.len(), 64);
    assert!(
        secret
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    );
    assert_eq!(redeem(owner.addr, token, "node").await.status, 401);
    let probe = redeem(owner.addr, token, "device").await;
    assert_eq!(probe.status, 422);
    assert!(!probe.body.contains(secret));
    let response = onboard(owner.addr, token, "@Bob", "Bob Kim").await;
    let bob = Device::from_pairing(owner.addr, response).await;
    assert_eq!(redeem(owner.addr, token, "device").await.status, 401);
    assert_ne!(bob.user, owner.user);
    let member = bob.get(ACCOUNTS).await;
    assert_eq!(member["me"]["username"], "bob");
    assert_eq!(member["me"]["name"], "Bob Kim");
    assert_eq!(bob.get(PEOPLE).await["profile"]["name"], "Bob Kim");
    assert_eq!(bob.get(SOCIAL).await["contacts"], json!([]));
    assert_eq!(member["me"]["role"], "member");
    assert_eq!(member["can_invite"], false);
    assert_eq!(member["members"], json!([]));
    assert_eq!(bob.write(ACCOUNTS, &invite).await.status, 403);
    let promote = json!({"op":"role", "user":bob.user, "role":"admin"});
    bob.deny(ACCOUNTS, &promote).await;
    owner.post(ACCOUNTS, &promote).await;
    let admin = bob.get(ACCOUNTS).await;
    assert_eq!(admin["me"]["role"], "admin");
    assert_eq!(admin["can_invite"], true);
    let eve = bob.invite("eve").await;
    let promote_eve = json!({"op":"role", "user":eve.user, "role":"admin"});
    bob.deny(ACCOUNTS, &promote_eve).await;
    let suspend_owner = json!({"op":"suspend", "user":owner.user, "suspended":true});
    bob.deny(ACCOUNTS, &suspend_owner).await;
    owner.deny(ACCOUNTS, &suspend_owner).await;
    let mut suspend = json!({"op":"suspend", "user":eve.user, "suspended":true});
    bob.post(ACCOUNTS, &suspend).await;
    assert_eq!(eve.read(ACCOUNTS).await.status, 403);
    let transfer = json!({"op":"transfer", "user":eve.user});
    owner.deny(ACCOUNTS, &transfer).await;
    suspend["suspended"] = json!(false);
    bob.post(ACCOUNTS, &suspend).await;
    bob.deny(ACCOUNTS, &transfer).await;
    owner.post(ACCOUNTS, &transfer).await;
    assert_eq!(eve.get(ACCOUNTS).await["me"]["role"], "owner");
    assert_eq!(owner.get(ACCOUNTS).await["me"]["role"], "admin");
    let token = device_token(&harness.db).await;
    let extra = Device::from_pairing(owner.addr, redeem(owner.addr, &token, "device").await).await;
    assert_eq!(extra.user, owner.user);
    assert_eq!(extra.get(ACCOUNTS).await["me"]["role"], "admin");
    let outstanding = bob.invitation().await;
    let demote = json!({"op":"role", "user":bob.user, "role":"member"});
    owner.deny(ACCOUNTS, &demote).await;
    eve.post(ACCOUNTS, &demote).await;
    assert_eq!(bob.get(ACCOUNTS).await["members"], json!([]));
    let token = &outstanding["token"];
    assert_eq!(redeem(owner.addr, token, "device").await.status, 401);
    let denied = onboard(owner.addr, token, "sam", "Sam").await;
    assert_eq!(denied.status, 401);
    finish(harness).await;
}

#[tokio::test]
async fn only_the_recipient_chooses_a_profile_and_can_correct_it_before_joining() {
    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let addr = owner.addr;
    let preset = json!({"op":"invite", "username":"bob", "name":"Bob"});
    assert_eq!(owner.write(ACCOUNTS, &preset).await.status, 400);
    let link = owner.invitation().await;
    let token = &link["token"];
    for (username, name) in [("a!", "Bob"), ("bob", " "), ("bob", "Bob\nSmith")] {
        let invalid = onboard(addr, token, username, name).await;
        assert_eq!(invalid.status, 400);
    }
    let forged = json!({
        "kind":"device", "token":token, "username":"bob", "name":"Bob", "role":"admin"
    });
    assert_eq!(pairing(addr, &forged).await.status, 400);
    let conflict = onboard(addr, token, "@OWNER", "Bob").await;
    assert_eq!(conflict.status, 409);
    assert_eq!(redeem(addr, token, "device").await.status, 422);
    let snapshot = owner.get(ACCOUNTS).await;
    assert_eq!(snapshot["members"], json!([snapshot["me"]]));
    let users: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.users")
        .fetch_one(&harness.pool)
        .await
        .expect("count all accounts, including unfinished ones");
    assert_eq!(users, 1);
    let bob = Device::from_pairing(addr, onboard(addr, token, "bob", "김보라").await).await;
    let member = bob.get(ACCOUNTS).await;
    assert_eq!(member["me"]["username"], "bob");
    assert_eq!(member["me"]["name"], "김보라");
    assert_eq!(member["me"]["role"], "member");
    finish(harness).await;
}

#[tokio::test]
async fn missing_createdb_blocks_member_links_but_not_device_pairing() {
    let (harness, _home) = start().await;
    let mut owner = Device::owner(&harness).await;
    let link = owner.invitation().await;
    let token = &link["token"];

    // This database's owner can assume pg_database_owner, which lacks
    // CREATEDB. No cluster role changes or privileges on other tests' data.
    sqlx::raw_sql(
        "GRANT USAGE ON SCHEMA croffle TO pg_database_owner; \
         GRANT ALL ON ALL TABLES IN SCHEMA croffle TO pg_database_owner; \
         GRANT ALL ON ALL SEQUENCES IN SCHEMA croffle TO pg_database_owner",
    )
    .execute(&harness.pool)
    .await
    .expect("allow workspace access");
    let restricted = sqlx::postgres::PgPoolOptions::new()
        .after_connect(|conn, _| {
            Box::pin(async move {
                sqlx::query("SET ROLE pg_database_owner")
                    .execute(conn)
                    .await?;
                Ok(())
            })
        })
        .connect_with(harness.db.options())
        .await
        .expect("connect without database creation access");
    let server = TestServer::start(restricted.clone()).await;
    owner.addr = server.addr();

    let unavailable = r#"{"error":"member_setup_unavailable"}"#;
    owner
        .write(ACCOUNTS, &json!({"op":"invite"}))
        .await
        .assert_json(503, unavailable);
    assert_eq!(redeem(owner.addr, token, "device").await.status, 422);
    onboard(owner.addr, token, "sam", "Sam")
        .await
        .assert_json(503, unavailable);
    let outstanding: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.member_invites")
        .fetch_one(&harness.pool)
        .await
        .expect("only the original invitation");
    assert_eq!(outstanding, 1);
    let device = owner.post(ACCOUNTS, &json!({"op":"pair"})).await;
    assert_eq!(owner.join(&device).await.user, owner.user);
    server.stop().await;
    restricted.close().await;

    // Restoring access lets the recipient finish with the original link.
    let retry = onboard(harness.addr(), token, "sam", "Sam").await;
    assert_eq!(retry.status, 200);
    finish(harness).await;
}

#[tokio::test]
async fn interrupted_workspace_setup_neither_publishes_a_member_nor_spends_the_link() {
    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let link = owner.invitation().await;
    let token = &link["token"];
    let database: String =
        sqlx::query_scalar("SELECT format('%I', 'croffle_user_' || id) FROM croffle.member_setup")
            .fetch_one(&harness.pool)
            .await
            .expect("next workspace name");
    // An open database without an ownership marker must not be adopted.
    sqlx::raw_sql(AssertSqlSafe(format!("CREATE DATABASE {database}")))
        .execute(&harness.pool)
        .await
        .expect("create unmarked database");
    let failed = onboard(owner.addr, token, "bob", "Bob").await;
    assert_eq!(failed.status, 503);
    let snapshot = owner.get(ACCOUNTS).await;
    assert_eq!(snapshot["members"], json!([snapshot["me"]]));
    assert_eq!(redeem(owner.addr, token, "device").await.status, 422);

    // Restore the state left by a crash just after CREATE DATABASE.
    sqlx::raw_sql(AssertSqlSafe(format!(
        "ALTER DATABASE {database} ALLOW_CONNECTIONS false"
    )))
    .execute(&harness.pool)
    .await
    .expect("close unmarked database");
    let retry = onboard(owner.addr, token, "sam", "Sam").await;
    let sam = Device::from_pairing(owner.addr, retry).await;
    assert_eq!(sam.get(ACCOUNTS).await["me"]["username"], "sam");
    let bob = owner.invite("bob").await;
    assert_ne!(sam.user, bob.user);
    finish(harness).await;
}

#[tokio::test]
async fn concurrent_recipients_cannot_spend_the_same_invitation_twice() {
    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let link = owner.invitation().await;
    let token = &link["token"];
    let (bob, eve) = tokio::join!(
        onboard(owner.addr, token, "bob", "Bob"),
        onboard(owner.addr, token, "eve", "Eve")
    );
    let (winner, other, username) = if bob.status == 200 {
        (bob, eve, "bob")
    } else {
        (eve, bob, "eve")
    };
    assert_eq!(other.status, 401);
    let member = Device::from_pairing(owner.addr, winner).await;
    assert_eq!(member.get(ACCOUNTS).await["me"]["username"], username);
    let replay = onboard(owner.addr, token, "sam", "Sam").await;
    assert_eq!(replay.status, 401);
    let snapshot = owner.get(ACCOUNTS).await;
    assert_eq!(snapshot["members"].as_array().expect("members").len(), 2);
    finish(harness).await;
}

#[tokio::test]
async fn expired_invitations_cannot_start_or_complete_onboarding() {
    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let link = owner.invitation().await;
    let token = &link["token"];
    assert_eq!(redeem(owner.addr, token, "device").await.status, 422);
    sqlx::query("UPDATE croffle.member_invites SET expires_at = clock_timestamp()")
        .execute(&harness.pool)
        .await
        .expect("expire the link while the recipient chooses a name");
    let expired = onboard(owner.addr, token, "bob", "Bob").await;
    assert_eq!(expired.status, 401);
    assert_eq!(redeem(owner.addr, token, "device").await.status, 401);
    finish(harness).await;
}

#[tokio::test]
async fn an_outstanding_invite_cannot_exceed_the_account_limit() {
    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let link = owner.invitation().await;
    sqlx::query(
        "INSERT INTO croffle.users (username, name, provisioned) \
         SELECT 'member' || n, 'Member', true FROM generate_series(1, 15) AS n",
    )
    .execute(&harness.pool)
    .await
    .expect("fill the directory before redemption");
    let full = onboard(owner.addr, &link["token"], "sam", "Sam").await;
    assert_eq!(full.status, 429);
    harness.finish().await;
}

#[tokio::test]
async fn profile_probes_and_registration_share_the_pairing_limit() {
    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let link = owner.invitation().await;
    let token = &link["token"];
    // The owner's pairing already used one of ten attempts from this address.
    for _ in 1..10 {
        assert_eq!(redeem(owner.addr, token, "device").await.status, 422);
    }
    let limited = onboard(owner.addr, token, "bob", "Bob").await;
    assert_eq!(limited.status, 429);
    finish(harness).await;
}

#[tokio::test]
async fn profile_fields_never_redeem_a_regular_pairing_token() {
    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let link = owner.post(ACCOUNTS, &json!({"op":"pair"})).await;
    let token = &link["token"];
    let response = onboard(owner.addr, token, "bob", "Bob").await;
    assert_eq!(response.status, 401);
    for body in [
        json!({"kind":"device", "token":token, "username":"bob"}),
        json!({"kind":"device", "token":token, "name":"Bob"}),
        json!({"kind":"device", "token":token, "username":null, "name":null}),
    ] {
        assert_eq!(pairing(owner.addr, &body).await.status, 400);
    }
    let second = owner.join(&link).await;
    assert_eq!(second.user, owner.user);
    assert_ne!(second.number, owner.number);
    let node = Auth::new(harness.pool.clone())
        .issue(Kind::Node)
        .await
        .expect("issue node pairing");
    let token = Value::String(node);
    let response = onboard(owner.addr, &token, "bob", "Bob").await;
    assert_eq!(response.status, 401);
    let node = parsed(redeem(owner.addr, &token, "node").await, 200);
    assert_eq!(node["kind"], "node");
    finish(harness).await;
}
