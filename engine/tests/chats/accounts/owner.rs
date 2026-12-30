//! Operator links for the original workspace, exercised through the same
//! pairing endpoint as member invitations.

use croffle_engine::auth::{Auth, Kind};
use croffle_engine::db;
use serde_json::json;

use super::{ACCOUNTS, Device, PEOPLE, onboard, pairing, redeem};
use crate::support::engine::device_token;
use crate::support::mcp::pair;
use crate::support::{Harness, TestDb, TestServer};

#[tokio::test]
async fn only_the_latest_link_can_set_up_the_original_owner_even_after_a_node_pairs() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let primary: String = sqlx::query_scalar("SELECT id FROM croffle.users WHERE is_primary")
        .fetch_one(&harness.pool)
        .await
        .expect("original workspace");
    let (_, node) = pair(&harness, Kind::Node).await;
    let stale = device_token(&harness.db).await;
    assert_eq!(redeem(addr, &stale, "device").await.status, 422);
    let token = device_token(&harness.db).await;
    assert_eq!(redeem(addr, &stale, "device").await.status, 401);
    assert_eq!(onboard(addr, &stale, "eve", "Eve").await.status, 401);
    assert_eq!(redeem(addr, &token, "node").await.status, 401);
    let probe = redeem(addr, &token, "device").await;
    assert_eq!(probe.status, 422);
    assert!(!probe.body.contains(token.as_str().expect("token")));
    let forged = json!({
        "kind":"device", "token":token, "username":"eve", "name":"Eve", "role":"owner"
    });
    assert_eq!(pairing(addr, &forged).await.status, 400);
    assert_eq!(onboard(addr, &token, "a!", "Alice").await.status, 400);
    assert_eq!(onboard(addr, &token, "alice", " ").await.status, 400);
    let auth = Auth::new(harness.pool.clone());
    assert_eq!(auth.devices().await.expect("node only").len(), 1);

    let response = onboard(addr, &token, "@Alice", "Alice Kim").await;
    let owner = Device::from_pairing(addr, response).await;
    assert_eq!(owner.user, primary);
    let snapshot = owner.get(ACCOUNTS).await;
    assert_eq!(snapshot["me"]["username"], "alice");
    assert_eq!(snapshot["me"]["name"], "Alice Kim");
    assert_eq!(snapshot["me"]["role"], "owner");
    assert_eq!(snapshot["members"], json!([snapshot["me"]]));
    assert_eq!(owner.get(PEOPLE).await["profile"]["id"], primary);
    auth.verify(&node)
        .await
        .expect("original node still paired");
    auth.verify(&owner.key).await.expect("same workspace");
    harness.finish().await;
}

#[tokio::test]
async fn owner_setup_expires_even_with_the_profile_form_open() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let token = device_token(&harness.db).await;
    let valid: bool = sqlx::query_scalar(
        "SELECT hash = sha256(decode($1, 'hex')) \
           AND expires_at > now() + interval '4 minutes' \
           AND expires_at <= now() + interval '5 minutes' FROM croffle.owner_setup",
    )
    .bind(token.as_str().expect("token"))
    .fetch_one(&harness.pool)
    .await
    .expect("hashed setup link with five-minute lifetime");
    assert!(valid);
    assert_eq!(redeem(addr, &token, "device").await.status, 422);
    sqlx::query(
        "UPDATE croffle.owner_setup SET expires_at = clock_timestamp() - interval '1 second'",
    )
    .execute(&harness.pool)
    .await
    .expect("expire the link");
    assert_eq!(onboard(addr, &token, "alice", "Alice").await.status, 401);
    assert_eq!(redeem(addr, &token, "device").await.status, 401);
    let fresh = device_token(&harness.db).await;
    let response = onboard(addr, &fresh, "owner", "Alice").await;
    let owner = Device::from_pairing(addr, response).await;
    assert_eq!(owner.get(ACCOUNTS).await["me"]["name"], "Alice");
    harness.finish().await;
}

#[tokio::test]
async fn failure_to_store_the_first_device_rolls_back_the_profile_and_link() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let token = device_token(&harness.db).await;
    sqlx::query("ALTER TABLE croffle.devices ADD CONSTRAINT nodes_only CHECK (kind = 'node')")
        .execute(&harness.pool)
        .await
        .expect("force device creation to fail");
    assert_eq!(onboard(addr, &token, "alice", "Alice").await.status, 503);
    let unchanged: bool = sqlx::query_scalar(
        "SELECT username = 'owner' AND name = 'Owner' FROM croffle.users WHERE is_primary",
    )
    .fetch_one(&harness.pool)
    .await
    .expect("original profile");
    assert!(unchanged);
    sqlx::query("ALTER TABLE croffle.devices DROP CONSTRAINT nodes_only")
        .execute(&harness.pool)
        .await
        .expect("allow device creation again");
    let response = onboard(addr, &token, "bob", "Bob").await;
    let owner = Device::from_pairing(addr, response).await;
    assert_eq!(owner.get(ACCOUNTS).await["me"]["username"], "bob");
    harness.finish().await;
}

#[tokio::test]
async fn competing_owner_profiles_create_only_the_winning_device() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let token = device_token(&harness.db).await;
    let (alice, bob) = tokio::join!(
        onboard(addr, &token, "alice", "Alice"),
        onboard(addr, &token, "bob", "Bob")
    );
    let (winner, loser, username, name) = if alice.status == 200 {
        (alice, bob, "alice", "Alice")
    } else {
        (bob, alice, "bob", "Bob")
    };
    assert_eq!(loser.status, 401);
    let owner = Device::from_pairing(addr, winner).await;
    assert_eq!(redeem(addr, &token, "device").await.status, 401);
    assert_eq!(onboard(addr, &token, "eve", "Eve").await.status, 401);
    let snapshot = owner.get(ACCOUNTS).await;
    assert_eq!(snapshot["me"]["username"], username);
    assert_eq!(snapshot["me"]["name"], name);
    let ids: Vec<i64> = sqlx::query_scalar("SELECT id FROM croffle.devices")
        .fetch_all(&harness.pool)
        .await
        .expect("paired devices");
    assert_eq!(ids, [owner.number]);
    harness.finish().await;
}

#[tokio::test]
async fn a_regular_pairing_permanently_invalidates_outstanding_owner_setup() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let token = device_token(&harness.db).await;
    assert_eq!(redeem(addr, &token, "device").await.status, 422);
    let first = Device::owner(&harness).await;
    let profile = first.get(ACCOUNTS).await;
    Auth::new(harness.pool.clone())
        .revoke(first.number)
        .await
        .expect("revoke the only device");
    assert_eq!(redeem(addr, &token, "device").await.status, 401);
    assert_eq!(onboard(addr, &token, "eve", "Eve").await.status, 401);
    let extra = device_token(&harness.db).await;
    let recovered = Device::from_pairing(addr, redeem(addr, &extra, "device").await).await;
    assert_eq!(recovered.get(ACCOUNTS).await["me"], profile["me"]);
    harness.finish().await;
}

#[tokio::test]
async fn upgrading_with_only_revoked_device_history_does_not_reopen_setup() {
    let db = TestDb::create().await;
    let pool = db.pool().await;
    db::migrator()
        .run_to(97, pool.raw())
        .await
        .expect("last migration before owner setup");
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.devices (kind, key_hash) \
         VALUES ('device', sha256('legacy'::bytea)) RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("legacy device on the default profile");
    // What a revocation did then: `Auth::revoke` needs the current schema.
    sqlx::query("DELETE FROM croffle.devices WHERE id = $1")
        .bind(id)
        .execute(&pool)
        .await
        .expect("revoke");
    let token = device_token(&db).await;
    let runtime = db::runtime(&pool).await.expect("runtime role");
    let server = TestServer::start(runtime).await;
    let addr = server.addr();
    assert_eq!(onboard(addr, &token, "eve", "Eve").await.status, 401);
    let owner = Device::from_pairing(addr, redeem(addr, &token, "device").await).await;
    let snapshot = owner.get(ACCOUNTS).await;
    assert_eq!(snapshot["me"]["username"], "owner");
    assert_eq!(snapshot["me"]["role"], "owner");
    Harness { db, pool, server }.finish().await;
}
