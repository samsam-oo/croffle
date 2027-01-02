use super::{ACCOUNTS, Device, finish, json, onboard, pairing, parsed, redeem, start};
use serde_json::Value;

const LINKS: &str = "/api/links";

fn claim(link: &Value, n: u32) -> Value {
    json!({"token":link["token"],"kind":"device","claim_id":format!("{n:032x}")})
}

fn cancel(link: &Value) -> Value {
    json!({"op":"cancel_link","kind":link["link"]["kind"],"id":link["link"]["id"]})
}

#[tokio::test]
async fn member_links_read_uses_only_one_connection_at_a_time() {
    use std::time::Duration;

    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let member = owner.invite("member").await;
    let mut reserved = Vec::new();
    for _ in 0..9 {
        reserved.push(harness.pool.begin().await.expect("reserve connection"));
    }
    let read = tokio::time::timeout(Duration::from_secs(1), member.read(LINKS)).await;
    for tx in reserved {
        tx.rollback().await.expect("release connection");
    }
    assert_eq!(
        read.expect("read needs only the remaining connection")
            .status,
        200
    );
    finish(harness).await;
}

/// A member's change needs a second connection while it holds the first. Many
/// at once must not all hold one and wait for another that none gives back.
#[tokio::test]
async fn many_member_changes_at_once_never_wait_for_each_others_connections() {
    use std::time::Duration;

    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let member = owner.invite("member").await;
    let mut reserved = Vec::new();
    for _ in 0..6 {
        reserved.push(harness.pool.begin().await.expect("reserve connection"));
    }
    let header = format!("Authorization: Bearer {}", member.key);
    for _ in 0..3 {
        let mut calls = tokio::task::JoinSet::new();
        for _ in 0..12 {
            let (addr, header) = (member.addr, header.clone());
            calls.spawn(async move {
                let headers = [header.as_str(), "Content-Type: application/json"];
                let body = r#"{"op":"pair"}"#;
                crate::support::request_with_body(addr, "POST", ACCOUNTS, &headers, body)
                    .await
                    .status
            });
        }
        // Waiting for a connection gives up only after five seconds.
        let statuses = tokio::time::timeout(Duration::from_secs(4), calls.join_all()).await;
        assert_eq!(statuses.expect("every change finishes"), [200; 12]);
    }
    for tx in reserved {
        tx.rollback().await.expect("release connection");
    }
    finish(harness).await;
}

#[tokio::test]
async fn deadlines_and_metadata_are_exact_and_validate_the_custom_instant() {
    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let now: i64 =
        sqlx::query_scalar("SELECT floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint")
            .fetch_one(&harness.pool)
            .await
            .expect("clock");
    for (op, kind) in [("pair", "device"), ("invite", "invite")] {
        for (expiry, ms) in [
            ("5m", 300_000),
            ("1h", 3_600_000),
            ("1d", 86_400_000),
            ("7d", 604_800_000),
        ] {
            let receipt = owner
                .post(ACCOUNTS, &json!({"op":op,"expiry":expiry}))
                .await;
            let link = &receipt["link"];
            assert_eq!(link["kind"], kind);
            assert_eq!(
                link["expires_at_ms"].as_i64().expect("deadline")
                    - link["created_at_ms"].as_i64().expect("issued"),
                ms
            );
            assert_eq!(link["reusable"], false);
            owner.post(ACCOUNTS, &cancel(&receipt)).await;
        }
        let at = now + 31_337_123;
        let issued = owner
            .post(
                ACCOUNTS,
                &json!({"op":op,"expiry":"date","expires_at_ms":at}),
            )
            .await;
        let list = owner.get(LINKS).await;
        let link = &list["links"][0];
        assert_eq!(link["id"], issued["link"]["id"]);
        assert_ne!(link["id"], issued["token"]);
        assert_eq!(
            list,
            json!({"links":[{"id":link["id"],"kind":kind,"issued_by":owner.user,"created_at_ms":issued["link"]["created_at_ms"],"expires_at_ms":at,"reusable":false,"use_count":0}]})
        );
        owner.post(ACCOUNTS, &cancel(&issued)).await;
        assert_eq!(owner.get(LINKS).await["links"], json!([]));
        for invalid in [
            json!({"expiry":"date"}),
            json!({"expiry":"date","expires_at_ms":now-1}),
            json!({"expiry":"date","expires_at_ms":now+367*86_400_000i64}),
            json!({"expiry":"never","expires_at_ms":at}),
            json!({"expiry":"2d"}),
            json!({"reusable":null}),
        ] {
            let mut body = invalid;
            body["op"] = json!(op);
            assert_eq!(owner.write(ACCOUNTS, &body).await.status, 400);
        }
    }
    finish(harness).await;
}

#[tokio::test]
async fn reusable_sign_in_counts_distinct_claims_and_cancellation_keeps_the_devices() {
    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let member = owner.invite("member").await;
    let receipt = member
        .post(
            ACCOUNTS,
            &json!({"op":"pair","expiry":"never","reusable":true}),
        )
        .await;
    assert!(receipt["link"]["expires_at_ms"].is_null());
    assert_eq!(owner.get(LINKS).await["links"], json!([]));
    assert_eq!(owner.write(ACCOUNTS, &cancel(&receipt)).await.status, 400);
    let addr = owner.addr;
    assert_eq!(redeem(addr, &receipt["token"], "device").await.status, 401);
    assert_eq!(redeem(addr, &receipt["token"], "node").await.status, 401);
    let same = claim(&receipt, 1);
    let other = claim(&receipt, 2);
    let (a, b, c) = tokio::join!(
        pairing(addr, &same),
        pairing(addr, &same),
        pairing(addr, &other)
    );
    let (winner, replay) = if a.status == 200 { (a, b) } else { (b, a) };
    assert_eq!(replay.status, 401);
    let first = Device::from_pairing(addr, winner).await;
    let second = Device::from_pairing(addr, c).await;
    assert_ne!(first.number, second.number);
    assert_eq!(first.user, member.user);
    assert_eq!(pairing(addr, &same).await.status, 401);
    let mut expected = receipt["link"].clone();
    expected["use_count"] = json!(2);
    assert_eq!(second.get(LINKS).await["links"], json!([expected]));
    first.post(ACCOUNTS, &cancel(&receipt)).await;
    assert_eq!(pairing(addr, &claim(&receipt, 3)).await.status, 401);
    assert_eq!(second.get(LINKS).await["links"], json!([]));
    assert_eq!(
        member
            .get("/api/devices")
            .await
            .as_array()
            .expect("devices")
            .len(),
        3
    );
    finish(harness).await;
}

#[tokio::test]
async fn reusable_invitations_share_management_but_never_account_authority() {
    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let admin = owner.invite("admin").await;
    owner
        .post(
            ACCOUNTS,
            &json!({"op":"role","user":admin.user,"role":"admin"}),
        )
        .await;
    let receipt = admin
        .post(
            ACCOUNTS,
            &json!({"op":"invite","expiry":"never","reusable":true}),
        )
        .await;
    let addr = owner.addr;
    assert_eq!(redeem(addr, &receipt["token"], "device").await.status, 422);
    assert_eq!(
        onboard(addr, &receipt["token"], "sam", "Sam").await.status,
        401
    );
    let signup = |n, name: &str| {
        let mut body = claim(&receipt, n);
        body["username"] = json!(name);
        body["name"] = json!(name);
        body
    };
    let one = signup(1, "sam");
    let two = signup(2, "jane");
    let (sam, jane, retry) = tokio::join!(
        pairing(addr, &one),
        pairing(addr, &two),
        pairing(addr, &one)
    );
    let (sam, retry) = if sam.status == 200 {
        (sam, retry)
    } else {
        (retry, sam)
    };
    assert_eq!(retry.status, 401);
    let sam = Device::from_pairing(addr, sam).await;
    let jane = Device::from_pairing(addr, jane).await;
    assert_ne!(sam.user, jane.user);
    assert_eq!(pairing(addr, &signup(1, "replay")).await.status, 401);
    assert_eq!(sam.get(LINKS).await["links"], json!([]));
    assert_eq!(sam.write(ACCOUNTS, &cancel(&receipt)).await.status, 403);
    let seen = &owner.get(LINKS).await["links"][0];
    assert_eq!(seen["use_count"], 2);
    assert_eq!(seen["issued_by"], json!(admin.user));
    let inviters: Vec<String> =
        sqlx::query_scalar("SELECT invited_by FROM croffle.users WHERE username IN ('sam','jane')")
            .fetch_all(&harness.pool)
            .await
            .expect("recorded inviter");
    assert_eq!(inviters.len(), 2);
    assert!(inviters.iter().all(|id| id == &admin.user));
    owner.post(ACCOUNTS, &cancel(&receipt)).await;
    assert_eq!(pairing(addr, &signup(3, "other")).await.status, 401);
    assert_eq!(admin.get(LINKS).await["links"], json!([]));
    assert_eq!(jane.get(ACCOUNTS).await["me"]["role"], "member");
    finish(harness).await;
}

#[tokio::test]
async fn the_permanent_limit_holds_across_concurrent_issuers_and_cancel_frees_a_slot() {
    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let other = owner
        .join(&owner.post(ACCOUNTS, &json!({"op":"pair"})).await)
        .await;
    let body = json!({"op":"pair","expiry":"never"});
    for _ in 0..4 {
        owner.post(ACCOUNTS, &body).await;
    }
    let (a, b) = tokio::join!(owner.write(ACCOUNTS, &body), other.write(ACCOUNTS, &body));
    let (ok, limited) = if a.status == 200 { (a, b) } else { (b, a) };
    assert_eq!(limited.status, 429);
    let receipt = parsed(ok, 200);
    owner.post(ACCOUNTS, &json!({"op":"pair"})).await;
    other.post(ACCOUNTS, &cancel(&receipt)).await;
    other.post(ACCOUNTS, &body).await;
    assert_eq!(
        owner.get(LINKS).await["links"]
            .as_array()
            .expect("links")
            .len(),
        6
    );
    finish(harness).await;
}

#[tokio::test]
async fn logout_removes_legacy_and_own_links_but_not_another_devices() {
    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let other = owner
        .join(&owner.post(ACCOUNTS, &json!({"op":"pair"})).await)
        .await;
    let old = other.post(ACCOUNTS, &json!({"op":"pair"})).await;
    let old_invite = other.invitation().await;
    for sql in [
        "UPDATE croffle.pairing_tokens SET created_at=NULL,issued_by_device=NULL",
        "UPDATE croffle.member_invites SET created_at=NULL,issued_by_device=NULL",
    ] {
        sqlx::query(sql)
            .execute(&harness.pool)
            .await
            .expect("legacy rows");
    }
    let node = other.post("/api/nodes/pair", &json!({})).await;
    let kept = other.invitation().await;
    let gone = owner
        .post(
            ACCOUNTS,
            &json!({"op":"invite","expiry":"never","reusable":true}),
        )
        .await;
    let device = owner
        .post(
            ACCOUNTS,
            &json!({"op":"pair","expiry":"never","reusable":true}),
        )
        .await;
    assert_eq!(
        owner
            .write(&format!("/api/devices/{}/revoke", owner.number), &json!({}))
            .await
            .status,
        200
    );
    for link in [&old, &old_invite, &gone, &device] {
        assert_eq!(pairing(owner.addr, &claim(link, 1)).await.status, 401);
    }
    assert_eq!(other.get(LINKS).await["links"], json!([kept["link"]]));
    assert_eq!(redeem(owner.addr, &node["token"], "node").await.status, 200);
    assert_eq!(
        onboard(owner.addr, &kept["token"], "sam", "Sam")
            .await
            .status,
        200
    );
    finish(harness).await;
}

#[tokio::test]
async fn resuming_or_promoting_again_never_reopens_links() {
    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let admin = owner.invite("admin").await;
    let role = |role: &str| json!({"op":"role","user":admin.user,"role":role});
    owner.post(ACCOUNTS, &role("admin")).await;
    let invite = json!({"op":"invite","expiry":"never","reusable":true});
    let demoted = admin.post(ACCOUNTS, &invite).await;
    owner.post(ACCOUNTS, &role("member")).await;
    owner.post(ACCOUNTS, &role("admin")).await;
    let suspended = admin.post(ACCOUNTS, &invite).await;
    let device = admin
        .post(
            ACCOUNTS,
            &json!({"op":"pair","expiry":"never","reusable":true}),
        )
        .await;
    let node = admin.post("/api/nodes/pair", &json!({})).await;
    let linked = admin.post("/api/nodes/linked", &json!({})).await;
    for value in [true, false] {
        owner
            .post(
                ACCOUNTS,
                &json!({"op":"suspend","user":admin.user,"suspended":value}),
            )
            .await;
    }
    for link in [&demoted, &suspended, &device] {
        assert_eq!(pairing(owner.addr, &claim(link, 1)).await.status, 401);
    }
    for link in [node, linked] {
        assert_eq!(redeem(owner.addr, &link["token"], "node").await.status, 401);
    }
    assert_eq!(admin.get(LINKS).await["links"], json!([]));
    finish(harness).await;
}
