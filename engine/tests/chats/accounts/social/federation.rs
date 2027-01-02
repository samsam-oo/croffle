//! Two real listeners and separate control databases. Only the AI CLI is
//! synthetic. Run the production worker one pass at a time, without sleeps.

use croffle_engine::http::AppState;
use croffle_engine::people;

use super::*;
use crate::{fakes, support};

mod display;
mod domain;
mod link;
mod retry;
mod upgrade;

const SETTINGS: &str = "/api/federation";

fn enabled(domain: &str) -> Value {
    json!({"enabled":true, "domain":domain, "allowed":[], "blocked":[]})
}

struct Engine {
    harness: Harness,
    state: AppState,
    fakes: Fakes,
    owner: Device,
}

impl Engine {
    async fn new(username: &str) -> Self {
        let (harness, fakes, state) = answers::with_worker().await;
        let owner = Device::owner(&harness).await;
        let profile = json!({"op":"update", "username":username, "name":username,
                             "status":"", "avatar":""});
        owner.post(ACCOUNTS, &profile).await;
        Self {
            harness,
            state,
            fakes,
            owner,
        }
    }

    async fn enable(&self) {
        let settings = enabled(&self.owner.addr.to_string());
        assert_eq!(self.owner.post(SETTINGS, &settings).await, settings);
    }

    async fn tick(&self) {
        people::tick(&self.state).await.expect("worker pass");
    }

    async fn finish(self) {
        drop(self.state);
        finish(self.harness).await;
    }
}

// An admission needs a header, the peer's audience check and the host's
// history. A guest publication similarly needs the host's ordered echo.
async fn exchange(a: &Engine, b: &Engine) {
    for _ in 0..3 {
        a.tick().await;
        b.tick().await;
    }
}

async fn connected() -> (Engine, Engine) {
    let a = Engine::new("alice").await;
    let b = Engine::new("bob").await;
    a.enable().await;
    b.enable().await;
    let (alice, bob) = (&a.owner, &b.owner);
    alice
        .post(SOCIAL, &request(&format!("bob@{}", bob.addr)))
        .await;
    exchange(&a, &b).await;
    bob.post(SOCIAL, &action("accept", alice)).await;
    exchange(&b, &a).await;
    for (viewer, peer) in [(alice, bob), (bob, alice)] {
        assert_eq!(
            contact(&viewer.get(SOCIAL).await, peer)["relation"],
            "friend"
        );
    }
    (a, b)
}

fn fresh(peer: &Device) -> Value {
    let mut chat = dm(peer);
    chat["fresh"] = json!(true);
    chat
}

async fn peer_social(a: &Engine, b: &Engine, body: Value) -> reqwest::StatusCode {
    use sha2::Digest as _;

    let domain = b.owner.addr.to_string();
    let seq: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.federation_sent AS s (domain, last_sent) VALUES ($1, 1) \
         ON CONFLICT (workspace_id, domain) DO UPDATE SET last_sent = s.last_sent + 1 RETURNING last_sent",
    )
    .bind(&domain)
    .fetch_one(&a.harness.pool)
    .await
    .expect("peer sequence");
    let bytes = serde_json::to_vec(&json!({"deliver":{
        "from":a.owner.addr.to_string(), "to":domain, "seq":seq,
        "nonce":"a".repeat(64), "kind":"social", "body":body
    }}))
    .expect("peer envelope");
    let proof = sha2::Sha256::digest(&bytes).to_vec();
    sqlx::query(
        "INSERT INTO croffle.federation_outbox (domain, seq, kind, body, proof, due) \
         VALUES ($1, $2, 'social', $3, $4, now() + interval '12 seconds')",
    )
    .bind(&domain)
    .bind(seq)
    .bind(body)
    .bind(proof)
    .execute(&a.harness.pool)
    .await
    .expect("live callback proof");
    let status = reqwest::Client::builder()
        .local_address(std::net::IpAddr::from([127, 0, 0, 2]))
        .build()
        .expect("independent peer source")
        .post(format!("http://{domain}/api/federation/exchange"))
        .header("content-type", "application/json")
        .body(bytes)
        .send()
        .await
        .expect("peer response")
        .status();
    sqlx::query("DELETE FROM croffle.federation_outbox WHERE domain = $1 AND seq = $2")
        .bind(domain)
        .bind(seq)
        .execute(&a.harness.pool)
        .await
        .expect("release callback proof");
    status
}

fn remote_request(id: usize, ticket: usize, username: &str) -> Value {
    json!({"op":"request", "ticket":format!("{ticket:032x}"), "username":username,
           "profile":{"id":format!("{id:032x}"), "username":"visitor",
                      "name":"Visitor", "status":"", "avatar":""}})
}

#[tokio::test]
async fn withdrawn_unaccepted_profiles_release_their_principals_and_avatars() {
    use base64::Engine as _;

    let a = Engine::new("alice").await;
    let b = Engine::new("bob").await;
    a.enable().await;
    b.enable().await;
    let avatar = format!(
        "data:image/jpeg;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(super::room_files::photo(256))
    );
    for id in 1..=3 {
        let mut body = remote_request(id, id, "bob");
        body["profile"]["avatar"] = json!(avatar);
        assert_eq!(peer_social(&a, &b, body).await, reqwest::StatusCode::OK);
        assert_eq!(
            b.owner.get(SOCIAL).await["contacts"][0]["relation"],
            "incoming"
        );
        assert_eq!(
            peer_social(
                &a,
                &b,
                json!({"op":"end", "ticket":format!("{id:032x}"),
                       "actor":format!("{id:032x}"), "target":b.owner.user}),
            )
            .await,
            reqwest::StatusCode::OK
        );
    }
    assert_eq!(b.owner.get(SOCIAL).await["contacts"], json!([]));
    let profiles: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.remote_people")
        .fetch_one(&b.harness.pool)
        .await
        .expect("retained profiles");
    let principals: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.social_principals p \
         WHERE NOT EXISTS (SELECT FROM croffle.users u WHERE u.id = p.id)",
    )
    .fetch_one(&b.harness.pool)
    .await
    .expect("retained remote principals");
    a.finish().await;
    b.finish().await;
    assert_eq!((profiles, principals), (0, 0));
}

#[tokio::test]
async fn social_replies_are_bounded_per_domain_and_resume_after_delivery() {
    let a = Engine::new("alice").await;
    let b = Engine::new("bob").await;
    a.enable().await;
    b.enable().await;
    for ticket in 1..=64 {
        assert_eq!(
            peer_social(&a, &b, remote_request(1, ticket, "unknown")).await,
            reqwest::StatusCode::OK
        );
    }
    let status = peer_social(&a, &b, remote_request(1, 65, "unknown")).await;
    let queued: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.federation_outbox WHERE domain = $1 AND kind = 'social'",
    )
    .bind(a.owner.addr.to_string())
    .fetch_one(&b.harness.pool)
    .await
    .expect("queued replies");
    assert!(queued <= 64, "one domain retained {queued} replies");
    assert_eq!(status, reqwest::StatusCode::TOO_MANY_REQUESTS);
    let received: i64 =
        sqlx::query_scalar("SELECT seq FROM croffle.federation_received WHERE domain = $1")
            .bind(a.owner.addr.to_string())
            .fetch_one(&b.harness.pool)
            .await
            .expect("retryable receive cursor");
    assert_eq!(received, 64);
    b.tick().await;
    b.tick().await;
    assert_eq!(
        peer_social(&a, &b, remote_request(1, 65, "unknown")).await,
        reqwest::StatusCode::OK
    );
    exchange(&a, &b).await;
    for engine in [&a, &b] {
        let waiting: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.federation_outbox")
            .fetch_one(&engine.harness.pool)
            .await
            .expect("recovered queue");
        assert_eq!(waiting, 0);
    }
    a.finish().await;
    b.finish().await;
}

#[tokio::test]
async fn refreshing_a_pending_request_coalesces_its_profile_reply() {
    let a = Engine::new("alice").await;
    let b = Engine::new("bob").await;
    a.enable().await;
    b.enable().await;
    for ticket in 1..=4 {
        assert_eq!(
            peer_social(&a, &b, remote_request(1, ticket, "bob")).await,
            reqwest::StatusCode::OK
        );
    }
    let replies: Vec<Value> = sqlx::query_scalar(
        "SELECT body FROM croffle.federation_outbox \
         WHERE domain = $1 AND kind = 'social' AND body->>'op' = 'resolved' ORDER BY seq",
    )
    .bind(a.owner.addr.to_string())
    .fetch_all(&b.harness.pool)
    .await
    .expect("pending profile replies");
    a.finish().await;
    b.finish().await;
    assert_eq!(
        replies.len(),
        1,
        "only the newest pending profile is needed"
    );
    assert_eq!(replies[0]["ticket"], format!("{:032x}", 4));
}

#[tokio::test]
async fn removing_a_peer_preserves_room_profiles_and_delivers_the_end_notice() {
    use base64::Engine as _;

    for historical_room in [false, true] {
        let (a, b) = connected().await;
        let avatar = format!(
            "data:image/jpeg;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(super::room_files::photo(256))
        );
        a.owner
            .post(
                ACCOUNTS,
                &json!({"op":"update", "username":"alice", "name":"Alice",
                        "status":"Reading", "avatar":avatar}),
            )
            .await;
        exchange(&a, &b).await;
        let room = if historical_room {
            let room = a.owner.post(SOCIAL, &fresh(&b.owner)).await["room"].clone();
            a.owner
                .post(PEOPLE, &send(&room, None, "Earlier post", false))
                .await;
            exchange(&a, &b).await;
            Some(room)
        } else {
            None
        };
        b.owner.post(SOCIAL, &action("remove", &a.owner)).await;
        let profile: Option<(String, String)> =
            sqlx::query_as("SELECT avatar, status FROM croffle.remote_people WHERE id = $1")
                .bind(&a.owner.user)
                .fetch_optional(&b.harness.pool)
                .await
                .expect("remaining profile");
        assert_eq!(
            profile,
            historical_room.then_some((avatar, "Reading".to_owned()))
        );
        exchange(&b, &a).await;
        assert_eq!(a.owner.get(SOCIAL).await["contacts"], json!([]));
        assert_eq!(b.owner.get(SOCIAL).await["contacts"], json!([]));
        if let Some(room) = room {
            let view = b.owner.get(PEOPLE).await;
            let copy = super::room(&view, &room);
            assert_eq!(copy["status"], "closed");
            assert_eq!(copy["messages"][0]["text"], "Earlier post");
        }
        a.finish().await;
        b.finish().await;
    }
}

#[tokio::test]
async fn a_block_retains_identity_without_an_unaccepted_profile_payload() {
    use base64::Engine as _;

    let a = Engine::new("alice").await;
    let b = Engine::new("bob").await;
    a.enable().await;
    b.enable().await;
    let id = format!("{:032x}", 1);
    let mut request = remote_request(1, 1, "bob");
    request["profile"]["status"] = json!("Reading");
    request["profile"]["avatar"] = json!(format!(
        "data:image/jpeg;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(super::room_files::photo(256))
    ));
    assert_eq!(peer_social(&a, &b, request).await, reqwest::StatusCode::OK);
    b.owner
        .post(SOCIAL, &json!({"op":"block", "user":id}))
        .await;
    let profile: (String, String) =
        sqlx::query_as("SELECT avatar, status FROM croffle.remote_people WHERE id = $1")
            .bind(&id)
            .fetch_one(&b.harness.pool)
            .await
            .expect("blocked identity");
    assert_eq!(profile, (String::new(), String::new()));
    b.owner
        .post(SOCIAL, &json!({"op":"unblock", "user":id}))
        .await;
    let retained: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT FROM croffle.social_principals WHERE id = $1)")
            .bind(id)
            .fetch_one(&b.harness.pool)
            .await
            .expect("released principal");
    a.finish().await;
    b.finish().await;
    assert!(!retained);
}

#[tokio::test]
async fn only_administrators_set_policy_and_own_domain_requests_stay_local() {
    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let bob = owner.invite("bob").await;
    assert_eq!(support::get(owner.addr, SETTINGS).await.status, 401);
    assert_eq!(owner.get(SETTINGS).await["enabled"], false);
    owner.deny(SOCIAL, &request("bob@other.example.com")).await;
    for invalid in [
        "https://chat.example.com",
        "chat.example.com:443",
        "127.0.0.1",
        "example.com/path",
    ] {
        owner.deny(SETTINGS, &enabled(invalid)).await;
    }
    let domain = "home.example.com";
    let mut policy = enabled(domain);
    policy["allowed"] = json!(["blocked.example.com", "ok.example.com"]);
    policy["blocked"] = json!(["blocked.example.com"]);
    assert_eq!(bob.write(SETTINGS, &policy).await.status, 403);
    assert_eq!(owner.post(SETTINGS, &policy).await, policy);
    assert_eq!(bob.get(SETTINGS).await, enabled(domain));
    for address in [
        "bob@blocked.example.com",
        "bob@other.example.com",
        "@bob@ok.example.com",
        "bob@@ok.example.com",
        "bob@ok.example.com/path",
        "bob@localhost",
    ] {
        owner.deny(SOCIAL, &request(address)).await;
    }
    assert_eq!(bob.get(SOCIAL).await["contacts"], json!([]));
    owner.post(SOCIAL, &request(&format!("bob@{domain}"))).await;
    assert_eq!(contact(&owner.get(SOCIAL).await, &bob)["username"], "bob");
    bob.post(SOCIAL, &action("reject", &owner)).await;
    friends(&owner, &bob, "bob").await;
    assert_eq!(contact(&bob.get(SOCIAL).await, &owner)["username"], "owner");

    owner
        .post(
            ACCOUNTS,
            &json!({"op":"role", "user":bob.user, "role":"admin"}),
        )
        .await;
    assert_eq!(bob.get(SETTINGS).await, policy);
    policy["enabled"] = json!(false);
    bob.post(SETTINGS, &policy).await;
    assert_eq!(owner.get(SETTINGS).await, policy);
    assert_eq!(
        bob.write(SETTINGS, &enabled("different.example.com"))
            .await
            .status,
        409
    );
    owner.post(SOCIAL, &dm(&bob)).await;
    finish(harness).await;
}

#[tokio::test]
async fn requests_need_acceptance_and_never_make_the_peer_a_member() {
    let a = Engine::new("alice").await;
    let b = Engine::new("bob").await;
    let (alice, bob) = (&a.owner, &b.owner);
    let local_bob = alice.invite("bob").await;
    a.enable().await;
    b.enable().await;
    let address = format!("bob@{}", bob.addr);
    let request_bob = request(&address);
    alice.post(SOCIAL, &request_bob).await;
    exchange(&a, &b).await;
    let outgoing = alice.get(SOCIAL).await;
    assert_eq!(contact(&outgoing, bob)["username"], address);
    assert_eq!(contact(&outgoing, bob)["relation"], "outgoing");
    assert_eq!(local_bob.get(SOCIAL).await["contacts"], json!([]));
    let incoming = bob.get(SOCIAL).await;
    assert_eq!(
        contact(&incoming, alice)["username"],
        format!("alice@{}", alice.addr)
    );
    assert_eq!(contact(&incoming, alice)["relation"], "incoming");
    let inbox = bob.get("/api/inbox").await;
    assert_eq!(inbox["items"][0]["kind"], "friend");
    assert_eq!(inbox["items"][0]["target"], alice.user);
    alice.deny(SOCIAL, &request_bob).await;
    alice.deny(SOCIAL, &action("accept", bob)).await;
    alice.deny(SOCIAL, &fresh(bob)).await;
    bob.deny(SOCIAL, &fresh(alice)).await;
    bob.post(SOCIAL, &action("accept", alice)).await;
    exchange(&b, &a).await;
    for (engine, peer) in [(&a, bob), (&b, alice)] {
        let viewer = &engine.owner;
        assert_eq!(
            contact(&viewer.get(SOCIAL).await, peer)["relation"],
            "friend"
        );
        let is_member: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT FROM croffle.users WHERE id = $1)")
                .bind(&peer.user)
                .fetch_one(&engine.harness.pool)
                .await
                .expect("check directory");
        assert!(!is_member);
        let directory = viewer.get(ACCOUNTS).await;
        assert!(
            !directory["members"]
                .as_array()
                .expect("members")
                .iter()
                .any(|m| m["id"] == peer.user)
        );
        viewer
            .deny(
                ACCOUNTS,
                &json!({"op":"suspend", "user":peer.user, "suspended":true}),
            )
            .await;
        let header = format!("Authorization: Bearer {}", peer.key);
        assert_eq!(
            support::request(viewer.addr, "GET", ACCOUNTS, &[&header])
                .await
                .status,
            401
        );
    }
    bob.post(
        ACCOUNTS,
        &json!({"op":"update", "username":"traveler", "name":"Bob",
                              "status":"Traveling", "avatar":""}),
    )
    .await;
    exchange(&b, &a).await;
    let renamed = alice.get(SOCIAL).await;
    assert_eq!(
        contact(&renamed, bob)["username"],
        format!("traveler@{}", bob.addr)
    );
    assert_eq!(contact(&renamed, bob)["status"], "Traveling");
    let id = &alice.post(SOCIAL, &fresh(bob)).await["room"];
    let post = send(id, None, "Hello", false);
    alice.post(PEOPLE, &post).await;
    exchange(&a, &b).await;
    assert_eq!(
        room(&bob.get(PEOPLE).await, id)["messages"][0]["text"],
        "Hello"
    );
    bob.post(SOCIAL, &action("block", alice)).await;
    exchange(&b, &a).await;
    assert_eq!(
        contact(&bob.get(SOCIAL).await, alice)["relation"],
        "blocked"
    );
    assert_eq!(alice.get(SOCIAL).await["contacts"], json!([]));
    for viewer in [alice, bob] {
        viewer.deny(PEOPLE, &post).await;
        let view = viewer.get(PEOPLE).await;
        let closed = room(&view, id);
        assert_eq!(closed["status"], "closed");
        assert_eq!(closed["messages"][0]["text"], "Hello");
    }
    bob.post(SOCIAL, &action("unblock", alice)).await;
    exchange(&b, &a).await;
    bob.deny(SOCIAL, &fresh(alice)).await;
    a.finish().await;
    b.finish().await;
}

#[tokio::test]
async fn deleting_a_bot_withdraws_remote_shares_and_undelivered_room_access() {
    let (a, b) = connected().await;
    let (alice, bob) = (&a.owner, &b.owner);
    let [guide, maps] = bots(bob, ["Guide", "Maps"]).await;
    bob.post(SOCIAL, &grant(alice, &[&guide, &maps])).await;
    let room_only = &alice.post(SOCIAL, &fresh(bob)).await["room"];
    exchange(&b, &a).await;
    let mut chat = fresh(bob);
    chat["members"][0]["bot_id"] = guide.clone();
    let shared = &alice.post(SOCIAL, &chat).await["room"];
    exchange(&a, &b).await;
    let post = send(shared, None, "Earlier post", false);
    alice.post(PEOPLE, &post).await;
    exchange(&a, &b).await;

    // Bob is a guest: his expansion is still waiting for the host.
    let seat = json!({"user":alice.user,"bot_ids":[]});
    let expand = json!({"op":"expand","room":room_only,"history":true,
        "known":[seat,{"user":bob.user,"bot_ids":[]}],
        "members":[seat,{"user":bob.user,"bot_ids":[guide]}]});
    bob.post(SOCIAL, &expand).await;
    bob.post("/api/bots/delete", &json!({"bot_id":guide})).await;
    exchange(&b, &a).await;
    assert_eq!(
        contact(&alice.get(SOCIAL).await, bob)["bots"],
        json!([{"id":maps,"name":"Maps"}])
    );
    alice.deny(SOCIAL, &chat).await;
    alice.deny(PEOPLE, &post).await;
    for viewer in [alice, bob] {
        let view = viewer.get(PEOPLE).await;
        let history = room(&view, shared);
        assert_eq!(history["status"], "closed");
        assert_eq!(history["messages"][0]["text"], post["text"]);
        let active = room(&view, room_only);
        assert_eq!(active["status"], "active");
        assert!(member(active, bob)["bot"].is_null());
    }
    a.finish().await;
    b.finish().await;
}

#[tokio::test]
async fn fresh_chats_expand_with_history_and_stop_delivery_to_a_departed_peer() {
    let (a, b) = connected().await;
    let (alice, bob) = (&a.owner, &b.owner);
    let carol = alice.invite("carol").await;
    friends(alice, &carol, "carol").await;
    let chat = fresh(bob);
    let id = &alice.post(SOCIAL, &chat).await["room"];
    alice
        .post(PEOPLE, &send(id, None, "First chat", false))
        .await;
    exchange(&a, &b).await;
    let second = &alice.post(SOCIAL, &chat).await["room"];
    assert_ne!(second, id);
    exchange(&a, &b).await;
    let post = send(id, None, "Reply from guest", false);
    carol.deny(PEOPLE, &post).await;
    let mut forged = post.clone();
    forged["author"] = json!(alice.user);
    bob.deny(PEOPLE, &forged).await;
    bob.post(PEOPLE, &post).await;
    exchange(&b, &a).await;
    let seat = |person: &Device| json!({"user":person.user, "bot_ids":[]});
    let known = json!([seat(alice), seat(bob)]);
    let suggest = json!({"op":"suggest", "members":known});
    for viewer in [alice, bob] {
        let view = viewer.get(PEOPLE).await;
        assert!(
            view["rooms"]
                .as_array()
                .expect("rooms")
                .iter()
                .all(|r| r["local"] == true)
        );
        assert_eq!(room(&view, second)["messages"], json!([]));
        assert_eq!(viewer.post(SOCIAL, &suggest).await["room"]["id"], *second);
        let messages = &room(&view, id)["messages"];
        assert_eq!(messages[0]["text"], "First chat");
        assert_eq!(messages[1]["author"], bob.user);
        assert_eq!(messages[1]["text"], "Reply from guest");
    }
    let expand = json!({"op":"expand", "room":id, "history":true, "known":known,
                        "members":[seat(alice),seat(bob),seat(&carol)]});
    alice.deny(SOCIAL, &expand).await;
    assert_eq!(carol.get(PEOPLE).await["rooms"], json!([]));
    carol
        .post(SOCIAL, &request(&format!("bob@{}", bob.addr)))
        .await;
    exchange(&a, &b).await;
    bob.post(SOCIAL, &action("accept", &carol)).await;
    exchange(&b, &a).await;
    assert_eq!(alice.post(SOCIAL, &expand).await, json!({"room":id}));
    exchange(&a, &b).await;
    let joined = carol.get(PEOPLE).await;
    let group = room(&joined, id);
    assert_eq!(member(group, &carol)["joined_after"], 2);
    assert_eq!(group["messages"][1]["text"], "Reply from guest");
    bob.post(PEOPLE, &send(id, None, "Hello group", false))
        .await;
    exchange(&b, &a).await;
    carol.post(PEOPLE, &send(id, None, "Welcome", false)).await;
    exchange(&a, &b).await;
    let before = bob.get(PEOPLE).await;
    let history = &room(&before, id)["messages"];
    assert_eq!(history[2]["author"], bob.user);
    assert_eq!(history[3]["author"], carol.user);
    for viewer in [alice, &carol] {
        assert_eq!(room(&viewer.get(PEOPLE).await, id)["messages"], *history);
    }
    bob.post(PEOPLE, &json!({"op":"close", "room":id})).await;
    exchange(&b, &a).await;
    bob.deny(PEOPLE, &post).await;
    alice
        .post(PEOPLE, &send(id, None, "After departure", false))
        .await;
    exchange(&a, &b).await;
    let remaining = carol.get(PEOPLE).await;
    let active = room(&remaining, id);
    assert_eq!(active["status"], "active");
    assert_eq!(member(active, bob)["left_after"], 4);
    assert_eq!(active["messages"][4]["text"], "After departure");
    let departed = bob.get(PEOPLE).await;
    assert_eq!(room(&departed, id)["status"], "closed");
    assert_eq!(room(&departed, id)["messages"], *history);
    a.finish().await;
    b.finish().await;
}

#[tokio::test]
async fn a_peer_checks_its_own_members_before_admitting_a_group_and_its_posts() {
    let (a, b) = connected().await;
    let (alice, bob) = (&a.owner, &b.owner);
    let carol = alice.invite("carol").await;
    bob.post(SOCIAL, &request(&format!("carol@{}", alice.addr)))
        .await;
    exchange(&b, &a).await;
    carol.post(SOCIAL, &action("accept", bob)).await;
    exchange(&a, &b).await;
    let group = json!({"op":"chat", "fresh":true, "title":"Plans", "bot_id":null,
         "members":[{"user":alice.user,"bot_id":null},{"user":carol.user,"bot_id":null}]});

    // Bob knows both people but cannot know whether they are friends.
    let refused = &bob.post(SOCIAL, &group).await["room"];
    bob.post(PEOPLE, &send(refused, None, "Unapproved audience", false))
        .await;
    exchange(&b, &a).await;
    assert_eq!(room(&bob.get(PEOPLE).await, refused)["status"], "closed");
    for viewer in [alice, &carol] {
        assert_eq!(viewer.get(PEOPLE).await["rooms"], json!([]));
    }
    fakes::assert_no_secret(&a.harness.pool, &[], &["Unapproved audience"]).await;

    friends(alice, &carol, "carol").await;
    let id = &bob.post(SOCIAL, &group).await["room"];
    assert_ne!(id, refused);
    bob.post(PEOPLE, &send(id, None, "Ready?", false)).await;
    exchange(&b, &a).await;
    // Two accounts on one guest engine post before the next worker pass.
    alice.post(PEOPLE, &send(id, None, "Yes", false)).await;
    carol.post(PEOPLE, &send(id, None, "Me too", false)).await;
    exchange(&a, &b).await;
    for viewer in [alice, bob, &carol] {
        let snapshot = viewer.get(PEOPLE).await;
        let [first, second, third] = room(&snapshot, id)["messages"]
            .as_array()
            .expect("messages")
            .as_slice()
        else {
            panic!("one ordered copy of each group post")
        };
        assert_eq!(first["author"], bob.user);
        assert_eq!(second["author"], alice.user);
        assert_eq!(third["author"], carol.user);
        assert_eq!(third["text"], "Me too");
    }
    a.finish().await;
    b.finish().await;
}

#[tokio::test]
async fn history_admitted_elsewhere_has_no_times_and_a_remote_member_suspends_quotes() {
    let (a, b) = connected().await;
    let (alice, bob) = (&a.owner, &b.owner);
    let carol = alice.invite("carol").await;
    friends(alice, &carol, "carol").await;
    carol
        .post(SOCIAL, &request(&format!("bob@{}", bob.addr)))
        .await;
    exchange(&a, &b).await;
    bob.post(SOCIAL, &action("accept", &carol)).await;
    exchange(&b, &a).await;
    let id = &alice.post(SOCIAL, &fresh(&carol)).await["room"];
    alice.post(PEOPLE, &send(id, None, "Ready?", false)).await;
    let first = alice.get(PEOPLE).await;
    let asked = &room(&first, id)["messages"][0]["id"];
    carol.post(PEOPLE, &quoting(id, "Almost", asked)).await;
    let before = alice.get(PEOPLE).await;
    let dated = times(&before, id);
    assert_eq!(copy(&before, id)["replies"], true);

    let seat = |person: &Device| json!({"user":person.user, "bot_ids":[]});
    let expand = json!({"op":"expand", "room":id, "history":true,
        "known":[seat(alice),seat(&carol)], "members":[seat(alice),seat(&carol),seat(bob)]});
    alice.post(SOCIAL, &expand).await;
    exchange(&a, &b).await;
    let admitted = bob.get(PEOPLE).await;
    assert_eq!(times(&admitted, id), [0, 0]);
    assert_eq!(copy(&admitted, id)["quotes"], json!({}));
    assert_eq!(copy(&admitted, id)["replies"], false);
    let shared = alice.get(PEOPLE).await;
    assert_eq!(times(&shared, id), dated);
    assert_eq!(copy(&shared, id)["quotes"], copy(&before, id)["quotes"]);
    assert_eq!(copy(&shared, id)["replies"], false);
    for sender in [alice, bob] {
        let post = quoting(id, "Bob would miss this", asked);
        assert_eq!(sender.write(PEOPLE, &post).await.status, 403);
    }

    let start = now();
    alice.post(PEOPLE, &send(id, None, "Hi Bob", false)).await;
    exchange(&a, &b).await;
    let live = times(&bob.get(PEOPLE).await, id);
    assert_eq!(live[..2], [0, 0]);
    assert!(start <= live[2] && live[2] <= now());

    bob.post(PEOPLE, &json!({"op":"close", "room":id})).await;
    exchange(&b, &a).await;
    assert_eq!(copy(&alice.get(PEOPLE).await, id)["replies"], true);
    carol.post(PEOPLE, &quoting(id, "Now I am", asked)).await;
    a.finish().await;
    b.finish().await;
}

#[tokio::test]
async fn remote_bot_access_requires_a_grant_and_only_reviewed_answers_cross_back() {
    let (a, b) = connected().await;
    let (alice, bob) = (&a.owner, &b.owner);
    let [guide, journal] = bots(bob, ["Guide", "Private journal"]).await;
    let [mine] = bots(alice, ["Scout"]).await;
    assert_eq!(guide, mine, "overlapping workspace bot IDs");
    configure(bob, &[&guide], &b.harness.pool, &b.fakes, "", TOKEN_A).await;
    configure(
        alice,
        &[&mine],
        &a.harness.pool,
        &a.fakes,
        "",
        fakes::TOKEN_B,
    )
    .await;
    let mut chat = fresh(bob);
    chat["bot_id"] = mine.clone();
    chat["members"][0]["bot_id"] = guide.clone();
    alice.deny(SOCIAL, &chat).await;
    bob.post(SOCIAL, &grant(alice, &[&guide])).await;
    // Simulate the same disclosure queued by an older peer. It is still
    // current, even though new grants advertise support for bot questions.
    let queued = sqlx::query(
        "UPDATE croffle.federation_outbox SET body = jsonb_set(body, '{bots,0,allow_bots}', 'false') \
         WHERE kind = 'social' AND body->>'op' = 'grants' AND body #> '{bots,0,allow_bots}' = 'true'",
    )
    .execute(&b.harness.pool)
    .await
    .expect("pre-upgrade grant delivery");
    assert_eq!(queued.rows_affected(), 1);
    exchange(&b, &a).await;
    let access = alice.get(SOCIAL).await;
    assert_eq!(
        contact(&access, bob)["bots"],
        json!([{"id":guide, "name":"Guide"}])
    );
    assert_eq!(alice.get(PEOPLE).await["rooms"], json!([]));
    let mut unauthorized = chat.clone();
    unauthorized["members"][0]["bot_id"] = journal;
    alice.deny(SOCIAL, &unauthorized).await;
    let id = &alice.post(SOCIAL, &chat).await["room"];
    exchange(&a, &b).await;
    assert_eq!(contact(&bob.get(SOCIAL).await, alice)["bots"], json!([]));
    let mut elsewhere = fresh(alice);
    elsewhere["members"][0]["bot_id"] = mine;
    bob.deny(SOCIAL, &elsewhere).await;
    for viewer in [alice, bob] {
        let snapshot = viewer.get(PEOPLE).await;
        let timeline = room(&snapshot, id);
        assert_eq!(member(timeline, bob)["allow_bots"], false);
        assert_eq!(member(timeline, alice)["allow_bots"], false);
    }
    let draft = "Private draft about the car park.";
    b.fakes.ask_owner(draft);
    let brief = "Ask Guide about times for the surprise party.";
    let public = "When can we meet?";
    a.fakes.review(&json!({"text":public}).to_string());
    let question = send(id, Some(bob), brief, true);
    alice.post(PEOPLE, &question).await;
    exchange(&a, &b).await;
    let offered = alice.get(PEOPLE).await;
    let messages = &room(&offered, id)["messages"];
    assert_eq!(messages[0]["author"], alice.user);
    assert_eq!(messages[0]["target"], bob.user);
    assert_eq!(messages[0]["via_bot"], true);
    assert_eq!(messages[0]["text"], public);
    assert_eq!(messages[1]["kind"], "offer");
    assert_eq!(messages[1]["text"], "Would you like me to check with them?");
    assert!(!offered.to_string().contains(draft));
    b.fakes.people(&[]);
    assert_eq!(messages[1]["author"], bob.user);
    assert_eq!(messages[1]["reply_to"], messages[0]["id"]);
    assert_eq!(bob.get(PEOPLE).await["pending"], json!([]));
    let confirm = json!({"op":"confirm", "room":id, "offer":messages[1]["id"]});
    bob.deny(PEOPLE, &confirm).await;
    alice.post(PEOPLE, &confirm).await;
    exchange(&a, &b).await;
    let inbox = bob.get(PEOPLE).await;
    let pending = &inbox["pending"][0];
    assert_eq!(pending["requester"], alice.user);
    assert_eq!(pending["question"], public);
    assert_eq!(pending["via_bot"], true);
    assert_eq!(pending["draft"], draft);
    assert!(pending.get("rule").is_none());
    let resolve = json!({"op":"resolve", "room":id, "request":pending["request"],
                         "action":"once", "text":"Friday morning."});
    alice.deny(PEOPLE, &resolve).await;
    bob.post(PEOPLE, &resolve).await;
    bob.deny(PEOPLE, &resolve).await;
    exchange(&b, &a).await;
    let result = alice.get(PEOPLE).await;
    let [_, _, consent, reply] = room(&result, id)["messages"]
        .as_array()
        .expect("messages")
        .as_slice()
    else {
        panic!("one question, offer, consent and decision")
    };
    assert_eq!(reply["reply_to"], consent["id"]);
    assert_eq!(reply["author"], bob.user);
    assert_eq!(reply["text"], "Friday morning.");
    let calls = b.fakes.lines("review-codex-alpha");
    assert_eq!(calls.len(), 1);
    assert!(calls[0].contains(public));
    assert!(!calls[0].contains(brief));
    assert!(!inbox.to_string().contains(brief));

    // In the reverse direction Scout is a room-only target. The guest's
    // delegated post needs the host's ordered echo just like a human post.
    b.fakes.review(&json!({"text":"Which path?"}).to_string());
    a.fakes
        .review(&json!({"kind":"reply","text":"The river path."}).to_string());
    let reverse = send(id, Some(alice), "Ask Scout for a route.", true);
    bob.post(PEOPLE, &reverse).await;
    exchange(&b, &a).await;
    let guest = bob.get(PEOPLE).await;
    let history = &room(&guest, id)["messages"];
    assert_eq!(room(&alice.get(PEOPLE).await, id)["messages"], *history);
    let [asked, answered] = &history.as_array().expect("history")[4..] else {
        panic!("one delegated question and answer")
    };
    assert_eq!(asked["author"], bob.user);
    assert_eq!(asked["via_bot"], true);
    assert_eq!(asked["target"], alice.user);
    assert_eq!(asked["text"], "Which path?");
    assert_eq!(answered["author"], alice.user);
    assert_eq!(answered["text"], "The river path.");
    assert_eq!(answered["reply_to"], asked["id"]);
    assert_eq!(a.fakes.lines("review-codex-bravo").len(), 2);
    assert_eq!(b.fakes.lines("review-codex-alpha").len(), 2);
    bob.deny(SOCIAL, &elsewhere).await;
    fakes::assert_no_secret(&a.harness.pool, &[], &[draft, "Private journal", TOKEN_A]).await;
    bob.post(SOCIAL, &revoke(alice, &guide)).await;
    exchange(&b, &a).await;
    assert_eq!(contact(&alice.get(SOCIAL).await, bob)["bots"], json!([]));
    alice.deny(SOCIAL, &chat).await;
    alice.deny(PEOPLE, &question).await;
    bob.deny(PEOPLE, &reverse).await;
    for viewer in [alice, bob] {
        assert_eq!(room(&viewer.get(PEOPLE).await, id)["status"], "closed");
    }

    // Bob can still bring Guide to one new chat. This time the ordering
    // engine must deliver a delegated question to a room-only guest bot.
    let mut pair = fresh(bob);
    pair["bot_id"] = chat["bot_id"].clone();
    let next = &alice.post(SOCIAL, &pair).await["room"];
    exchange(&a, &b).await;
    let ask = send(next, Some(bob), brief, true);
    alice.deny(PEOPLE, &ask).await;
    let scout = json!({"user":alice.user,"bot_ids":[chat["bot_id"]]});
    let expand = json!({"op":"expand", "room":next, "history":true,
        "known":[scout,{"user":bob.user,"bot_ids":[]}],
        "members":[scout,{"user":bob.user,"bot_ids":[guide]}]});
    bob.post(SOCIAL, &expand).await;
    exchange(&b, &a).await;
    a.fakes.review(&json!({"text":public}).to_string());
    b.fakes
        .review(&json!({"kind":"reply","text":"Saturday."}).to_string());
    alice.post(PEOPLE, &ask).await;
    exchange(&a, &b).await;
    for viewer in [alice, bob] {
        let view = viewer.get(PEOPLE).await;
        let log = &room(&view, next)["messages"];
        assert_eq!(log[0]["text"], public);
        assert_eq!(log[1]["reply_to"], log[0]["id"]);
        assert_eq!(log[1]["text"], "Saturday.");
        assert_eq!(room(&view, id)["status"], "closed");
    }
    assert_eq!(contact(&alice.get(SOCIAL).await, bob)["bots"], json!([]));
    alice.deny(SOCIAL, &chat).await;
    a.finish().await;
    b.finish().await;
}

/// Between engines silence is an ordinary reply, which also one from before
/// takes: it knows of no other kind or field.
#[tokio::test]
async fn a_silent_answer_crosses_to_another_engine_as_an_ordinary_reply() {
    let (a, b) = connected().await;
    let (alice, bob) = (&a.owner, &b.owner);
    let [guide] = bots(bob, ["Guide"]).await;
    configure(bob, &[&guide], &b.harness.pool, &b.fakes, "", TOKEN_A).await;
    bob.post(SOCIAL, &grant(alice, &[&guide])).await;
    exchange(&b, &a).await;
    let mut chat = fresh(bob);
    chat["members"][0]["bot_id"] = guide.clone();
    let id = &alice.post(SOCIAL, &chat).await["room"];
    exchange(&a, &b).await;
    b.fakes.review(&json!({"kind":"silent"}).to_string());
    alice
        .post(PEOPLE, &send(id, Some(bob), "Thanks!", false))
        .await;
    exchange(&a, &b).await;
    exchange(&b, &a).await;
    for viewer in [alice, bob] {
        let snapshot = viewer.get(PEOPLE).await;
        let messages = room(&snapshot, id)["messages"].as_array().expect("log");
        let [question, reply] = messages.as_slice() else {
            panic!("one question and its end: {messages:?}")
        };
        let mut fields: Vec<&str> = reply
            .as_object()
            .expect("a message")
            .keys()
            .map(String::as_str)
            .collect();
        fields.sort_unstable();
        assert_eq!(
            fields,
            [
                "author", "id", "kind", "reply_to", "target", "text", "via_bot"
            ]
        );
        assert_eq!(reply["reply_to"], question["id"]);
        assert_eq!(reply["kind"], "reply");
        assert_eq!(reply["text"], "(no reply)");
    }
    assert_eq!(alice.get("/api/inbox").await["items"], json!([]));
    a.finish().await;
    b.finish().await;
}
