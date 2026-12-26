//! Account management over one listener. Only the first pairing link comes
//! from the operator. Members and additional devices join through the app.

use std::net::SocketAddr;

use croffle_engine::ai::Ai;
use croffle_engine::auth::Kind;
use croffle_engine::db;
use croffle_engine::http::{self, AppState};
use croffle_engine::ingress::IngressPolicy;
use serde_json::{Value, json};
use sqlx::AssertSqlSafe;

use crate::fakes::Fakes;
use crate::mcp::pair;
use crate::support::{self, Harness, RawResponse, TestDb, TestServer};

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

/// Drop only this test's member databases, including any unpaired invitees.
pub(super) async fn finish(harness: Harness) {
    harness.server.stop().await;
    let drops: Vec<String> = sqlx::query_scalar(
        "SELECT format('DROP DATABASE IF EXISTS %I WITH (FORCE)', 'croffle_user_' || id) \
         FROM croffle.users WHERE NOT is_primary",
    )
    .fetch_all(&harness.pool)
    .await
    .expect("list member databases");
    for statement in drops {
        sqlx::raw_sql(AssertSqlSafe(statement))
            .execute(&harness.pool)
            .await
            .expect("drop member database");
    }
    harness.pool.close().await;
    harness.db.drop_database().await;
}

fn parsed(response: RawResponse, expected: u16) -> Value {
    assert_eq!(response.status, expected);
    response.assert_security_headers();
    serde_json::from_str(&response.body).expect("JSON response")
}

async fn redeem(addr: SocketAddr, token: &Value, kind: &str) -> RawResponse {
    support::request_with_body(
        addr,
        "POST",
        "/api/pair",
        &[JSON],
        &json!({"kind":kind, "token":token}).to_string(),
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
    async fn authenticated(addr: SocketAddr, number: i64, key: String) -> Self {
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

    pub(super) async fn join(&self, link: &Value) -> Self {
        let body = parsed(redeem(self.addr, &link["token"], "device").await, 200);
        let number = body["id"].as_i64().expect("device ID");
        let key = body["key"].as_str().expect("device key").to_owned();
        Self::authenticated(self.addr, number, key).await
    }

    pub(super) async fn invite(&self, username: &str) -> Self {
        let invite = json!({"op":"invite", "username":username, "name":username});
        self.join(&self.post(ACCOUNTS, &invite).await).await
    }

    pub(super) async fn read(&self, path: &str) -> RawResponse {
        let header = format!("Authorization: Bearer {}", self.key);
        support::request(self.addr, "GET", path, &[&header]).await
    }

    pub(super) async fn get(&self, path: &str) -> Value {
        parsed(self.read(path).await, 200)
    }

    async fn write(&self, path: &str, body: &Value) -> RawResponse {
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
    let invite = json!({"op":"invite", "name":"Bob", "username":"bob"});
    let link = owner.post(ACCOUNTS, &invite).await;
    let token = &link["token"];
    assert_eq!(redeem(owner.addr, token, "node").await.status, 401);
    let bob = owner.join(&link).await;
    assert_eq!(redeem(owner.addr, token, "device").await.status, 401);
    assert_ne!(bob.user, owner.user);
    let member = bob.get(ACCOUNTS).await;
    assert_eq!(member["me"]["username"], "bob");
    assert_eq!(member["me"]["role"], "member");
    assert_eq!(member["can_invite"], false);
    assert_eq!(member["members"], json!([]));
    assert_eq!(owner.write(ACCOUNTS, &invite).await.status, 409);
    let invite_eve = json!({"op":"invite", "username":"eve", "name":"Eve"});
    bob.deny(ACCOUNTS, &invite_eve).await;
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
    let demote = json!({"op":"role", "user":bob.user, "role":"member"});
    owner.deny(ACCOUNTS, &demote).await;
    eve.post(ACCOUNTS, &demote).await;
    assert_eq!(bob.get(ACCOUNTS).await["members"], json!([]));
    finish(harness).await;
}
