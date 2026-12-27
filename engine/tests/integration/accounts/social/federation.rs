//! Two real listeners and separate control databases. Only the AI CLI is
//! synthetic. Run the production worker one pass at a time, without sleeps.

use croffle_engine::http::AppState;
use croffle_engine::people;

use super::*;
use crate::{fakes, support};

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
async fn remote_bot_access_requires_a_grant_and_only_reviewed_answers_cross_back() {
    let (a, b) = connected().await;
    let (alice, bob) = (&a.owner, &b.owner);
    let [guide, journal] = bots(bob, ["Guide", "Private journal"]).await;
    let [mine] = bots(alice, ["Scout"]).await;
    assert_eq!(guide, mine, "overlapping workspace bot IDs");
    configure(bob, &[&guide], &b.harness.pool, &b.fakes, "", TOKEN_A).await;
    let mut chat = fresh(bob);
    chat["bot_id"] = mine.clone();
    chat["members"][0]["bot_id"] = guide.clone();
    alice.deny(SOCIAL, &chat).await;
    let give = json!({"op":"grant", "user":alice.user, "bot_ids":[guide]});
    bob.post(SOCIAL, &give).await;
    exchange(&b, &a).await;
    let access = alice.get(SOCIAL).await;
    assert_eq!(
        contact(&access, bob)["bots"],
        json!([{"id":guide, "name":"Guide", "allow_bots":false}])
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
    alice
        .deny(PEOPLE, &send(id, Some(bob), "Ask through Scout", true))
        .await;
    let rules = "Omit the trailhead address.";
    bob.post(SOCIAL, &share(alice, &[&grant(&guide, true, rules)]))
        .await;
    exchange(&b, &a).await;
    let updated = alice.get(SOCIAL).await;
    assert_eq!(
        contact(&updated, bob)["bots"],
        json!([{"id":guide, "name":"Guide", "allow_bots":true}])
    );
    assert!(!updated.to_string().contains(rules));
    assert_eq!(
        member(room(&alice.get(PEOPLE).await, id), bob)["allow_bots"],
        true
    );
    let draft = "Private draft about the car park.";
    let proposal = "Consider disclosing weekends.";
    b.fakes.review(
        &json!({"kind":"offer", "language":"en", "draft":draft, "rule":proposal}).to_string(),
    );
    let question = send(id, Some(bob), "When can we meet?", false);
    alice.post(PEOPLE, &question).await;
    exchange(&a, &b).await;
    let offered = alice.get(PEOPLE).await;
    let messages = &room(&offered, id)["messages"];
    assert_eq!(messages[1]["kind"], "offer");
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
    assert_eq!(pending["draft"], draft);
    assert_eq!(pending["rule"], proposal);
    let resolve = json!({"op":"resolve", "room":id, "request":pending["request"],
                         "action":"once", "text":"Friday morning.", "rule":""});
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
    assert!(calls[0].contains(rules));
    fakes::assert_no_secret(
        &a.harness.pool,
        &[],
        &[rules, draft, proposal, "Private journal", TOKEN_A],
    )
    .await;
    bob.post(SOCIAL, &share(alice, &[])).await;
    exchange(&b, &a).await;
    assert_eq!(contact(&alice.get(SOCIAL).await, bob)["bots"], json!([]));
    alice.deny(SOCIAL, &chat).await;
    alice.deny(PEOPLE, &question).await;
    for viewer in [alice, bob] {
        assert_eq!(room(&viewer.get(PEOPLE).await, id)["status"], "closed");
    }
    a.finish().await;
    b.finish().await;
}
