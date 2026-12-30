//! Accounts over one listener: a served engine with a fake AI home, and its
//! paired devices.

use std::net::SocketAddr;

use croffle_engine::ai::Ai;
use croffle_engine::auth::Kind;
use croffle_engine::http::{self, AppState};
use croffle_engine::ingress::IngressPolicy;
use serde_json::{Value, json};

use super::mcp::pair;
use super::{Harness, RawResponse, TestDb, TestServer};
use crate::fakes::Fakes;

pub const ACCOUNTS: &str = "/api/accounts";
const JSON: &str = "Content-Type: application/json";

/// Each installation gets its own AI home, including all member profiles.
/// `pool` is the primary runtime pool created by `start`.
pub async fn serve(pool: &croffle_engine::db::PgPool, fakes: &Fakes) -> TestServer {
    let ai = Ai::new(fakes.home()).with_bins(fakes.codex(), fakes.claude());
    let state = AppState::with_ai(pool.clone(), ai);
    TestServer::serve(http::router(state), IngressPolicy::default()).await
}

pub async fn start() -> (Harness, Fakes) {
    let db = TestDb::migrated().await;
    let admin = db.pool().await;
    let pool = croffle_engine::db::runtime(&admin)
        .await
        .expect("runtime role");
    admin.close().await;
    let fakes = Fakes::new();
    let server = serve(&pool, &fakes).await;
    (Harness { db, pool, server }, fakes)
}

pub async fn finish(harness: Harness) {
    harness.server.stop().await;
    finish_databases(harness.db, harness.pool).await;
}

/// All workspace rows belong to this test's one disposable database.
pub async fn finish_databases(db: TestDb, pool: croffle_engine::db::PgPool) {
    pool.close().await;
    db.drop_database().await;
}

/// Make the next workspace reuse concrete object numbers from another one.
/// Only the isolated test's migration-role pool may alter its sequences.
pub async fn repeat_ids(db: &TestDb, ids: &[(&str, i64)]) {
    let admin = db.pool().await;
    for &(table, id) in ids {
        let repeated: Option<i64> = sqlx::query_scalar(
            "SELECT setval(pg_get_serial_sequence(format('croffle.%I', $1::text), 'id'), $2, false)",
        )
        .bind(table)
        .bind(id)
        .fetch_one(&admin)
        .await
        .expect("reuse a workspace-local object number");
        assert_eq!(repeated, Some(id), "{table} must have an identity sequence");
    }
    admin.close().await;
}

pub fn parsed(response: RawResponse, expected: u16) -> Value {
    assert_eq!(response.status, expected);
    if !response.is_rpc() {
        response.assert_security_headers();
    }
    serde_json::from_str(&response.body).expect("JSON response")
}

pub async fn pairing(addr: SocketAddr, body: &Value) -> RawResponse {
    super::request_with_body(addr, "POST", "/api/pair", &[JSON], &body.to_string()).await
}

pub async fn redeem(addr: SocketAddr, token: &Value, kind: &str) -> RawResponse {
    pairing(addr, &json!({"kind":kind, "token":token})).await
}

pub async fn onboard(addr: SocketAddr, token: &Value, username: &str, name: &str) -> RawResponse {
    pairing(
        addr,
        &json!({"kind":"device", "token":token, "username":username, "name":name}),
    )
    .await
}

pub struct Device {
    pub addr: SocketAddr,
    pub key: String,
    pub number: i64,
    pub user: String,
}

impl Device {
    pub async fn authenticated(addr: SocketAddr, number: i64, key: String) -> Self {
        let header = format!("Authorization: Bearer {key}");
        let snapshot = parsed(super::request(addr, "GET", ACCOUNTS, &[&header]).await, 200);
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

    pub async fn owner(harness: &Harness) -> Self {
        let (number, key) = pair(harness, Kind::Device).await;
        Self::authenticated(harness.addr(), number, key).await
    }

    pub async fn from_pairing(addr: SocketAddr, response: RawResponse) -> Self {
        let body = parsed(response, 200);
        assert_eq!(body["kind"], "device");
        let number = body["id"].as_i64().expect("device ID");
        let key = body["key"].as_str().expect("device key").to_owned();
        Self::authenticated(addr, number, key).await
    }

    pub async fn join(&self, link: &Value) -> Self {
        Self::from_pairing(self.addr, redeem(self.addr, &link["token"], "device").await).await
    }

    pub async fn invitation(&self) -> Value {
        self.post(ACCOUNTS, &json!({"op":"invite"})).await
    }

    pub async fn invite(&self, username: &str) -> Self {
        let link = self.invitation().await;
        let response = onboard(self.addr, &link["token"], username, username).await;
        Self::from_pairing(self.addr, response).await
    }

    pub async fn read(&self, path: &str) -> RawResponse {
        let header = format!("Authorization: Bearer {}", self.key);
        super::request(self.addr, "GET", path, &[&header]).await
    }

    pub async fn get(&self, path: &str) -> Value {
        parsed(self.read(path).await, 200)
    }

    pub async fn write(&self, path: &str, body: &Value) -> RawResponse {
        let header = format!("Authorization: Bearer {}", self.key);
        super::request_with_body(self.addr, "POST", path, &[JSON, &header], &body.to_string()).await
    }

    pub async fn post(&self, path: &str, body: &Value) -> Value {
        parsed(self.write(path, body).await, 200)
    }

    pub async fn deny(&self, path: &str, body: &Value) {
        let status = self.write(path, body).await.status;
        assert!((400..500).contains(&status), "{path}: got {status}");
    }

    pub async fn bot(&self, name: &str) -> Value {
        parsed(self.write("/api/bots", &json!({"name":name})).await, 201)
    }
}
