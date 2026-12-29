//! A second listener on the same engine stands in for its new public name.
//! The old one stays reachable, as DNS often does after a move.

use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::middleware::{self, Next};
use croffle_engine::http;
use croffle_engine::ingress::IngressPolicy;
use tokio::sync::Notify;

use super::*;
use crate::support::TestServer;

fn change(from: &str, to: &str) -> Value {
    let mut body = enabled(to);
    body["from"] = json!(from);
    body
}

fn confirmed(from: &str, to: &str) -> Value {
    let mut body = change(from, to);
    body["confirm"] = json!(true);
    body
}

async fn listener(engine: &Engine) -> TestServer {
    TestServer::serve(http::router(engine.state.clone()), IngressPolicy::default()).await
}

/// Skip the backoff of deliveries that the old name refused.
async fn retry_now(engine: &Engine) {
    sqlx::query("UPDATE croffle.federation_outbox SET due = now() WHERE proof IS NULL")
        .execute(&engine.harness.pool)
        .await
        .expect("advance retries");
}

async fn count(engine: &Engine, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql)
        .fetch_one(&engine.harness.pool)
        .await
        .expect("count")
}

fn has(snapshot: &Value, peer: &Device) -> bool {
    snapshot["contacts"]
        .as_array()
        .expect("contacts")
        .iter()
        .any(|contact| contact["id"] == peer.user)
}

async fn befriend(from: &Engine, to: &Engine, username: &str) {
    let (asker, other) = (&from.owner, &to.owner);
    asker.post(SOCIAL, &request(username)).await;
    exchange(from, to).await;
    other.post(SOCIAL, &action("accept", asker)).await;
    exchange(to, from).await;
    assert_eq!(
        contact(&asker.get(SOCIAL).await, other)["relation"],
        "friend"
    );
    assert_eq!(
        contact(&other.get(SOCIAL).await, asker)["relation"],
        "friend"
    );
}

#[tokio::test]
async fn without_remote_relations_the_domain_changes_freely_but_never_from_a_stale_editor() {
    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let bob = owner.invite("bob").await;
    friends(&owner, &bob, "bob").await;
    let chat = &owner.post(SOCIAL, &dm(&bob)).await["room"];
    let [one, two, three] = ["one.example.com", "two.example.com", "three.example.com"];
    owner.post(SETTINGS, &enabled(one)).await;
    assert_eq!(bob.write(SETTINGS, &change(one, two)).await.status, 403);

    // The answer keeps its shape, and repeating the request is no conflict.
    for _ in 0..2 {
        assert_eq!(owner.post(SETTINGS, &change(one, two)).await, enabled(two));
    }
    let conflict = json!({"error":"conflict"});
    for stale in [enabled(one), change(one, one), confirmed(one, three)] {
        assert_eq!(parsed(owner.write(SETTINGS, &stale).await, 409), conflict);
    }
    let mut off = enabled(two);
    off["enabled"] = json!(false);
    off["blocked"] = json!(["blocked.example.com"]);
    assert_eq!(owner.post(SETTINGS, &off).await, off);
    off["domain"] = json!("");
    assert_eq!(owner.write(SETTINGS, &off).await.status, 409);
    off["from"] = json!(two);
    assert_eq!(owner.write(SETTINGS, &off).await.status, 400);
    off["domain"] = json!(three);
    owner.post(SETTINGS, &off).await;
    assert_eq!(owner.get(SETTINGS).await["domain"], three);

    owner
        .post(
            ACCOUNTS,
            &json!({"op":"role", "user":bob.user, "role":"admin"}),
        )
        .await;
    let (first, second) = (change(three, one), change(three, two));
    let (mine, theirs) = tokio::join!(owner.write(SETTINGS, &first), bob.write(SETTINGS, &second));
    let winner = match (mine.status, theirs.status) {
        (200, 409) => one,
        (409, 200) => two,
        other => panic!("exactly one editor wins: {other:?}"),
    };
    assert_eq!(bob.get(SETTINGS).await, enabled(winner));

    assert_eq!(
        contact(&bob.get(SOCIAL).await, &owner)["relation"],
        "friend"
    );
    bob.post(PEOPLE, &send(chat, None, "Still here", false))
        .await;
    let carol = owner.invite("carol").await;
    owner
        .post(SOCIAL, &request(&format!("carol@{winner}")))
        .await;
    assert_eq!(
        contact(&carol.get(SOCIAL).await, &owner)["relation"],
        "incoming"
    );
    finish(harness).await;
}

#[tokio::test]
async fn a_confirmed_change_ends_remote_relations_and_people_can_add_each_other_again() {
    let (a, b) = connected().await;
    let (alice, bob) = (&a.owner, &b.owner);
    let [guide] = bots(bob, ["Guide"]).await;
    let [scout] = bots(alice, ["Scout"]).await;
    bob.post(SOCIAL, &grant(alice, &[&guide])).await;
    alice.post(SOCIAL, &grant(bob, &[&scout])).await;
    let carol = alice.invite("carol").await;
    friends(alice, &carol, "carol").await;
    alice.post(SOCIAL, &grant(&carol, &[&scout])).await;
    let local = &alice.post(SOCIAL, &dm(&carol)).await["room"];
    carol
        .post(SOCIAL, &request(&format!("bob@{}", bob.addr)))
        .await;
    let hosted = &alice.post(SOCIAL, &fresh(bob)).await["room"];
    alice
        .post(PEOPLE, &send(hosted, None, "Hello", false))
        .await;
    exchange(&a, &b).await;
    let joined = &bob.post(SOCIAL, &fresh(alice)).await["room"];
    bob.post(PEOPLE, &send(joined, None, "Hi", false)).await;
    exchange(&b, &a).await;

    let old = alice.addr.to_string();
    let server = listener(&a).await;
    let new = server.addr().to_string();
    let unsent = "Not delivered yet";
    alice.post(PEOPLE, &send(hosted, None, unsent, false)).await;
    let before = alice.get(SOCIAL).await;
    let refused = alice.write(SETTINGS, &change(&old, &new)).await;
    assert_eq!(
        parsed(refused, 409),
        json!({"error":"domain_in_use", "friends":1, "requests":1, "chats":2})
    );
    assert_eq!(alice.get(SETTINGS).await, enabled(&old));
    assert_eq!(alice.get(SOCIAL).await, before);

    // A worker stopped between leasing the delivery and sending it. Its
    // callback proves the lease only while the engine still has that name.
    let commitment: String = sqlx::query_scalar(
        "UPDATE croffle.federation_outbox SET proof = decode(repeat('ab', 32), 'hex'), \
         due = now() + interval '1 minute' RETURNING encode(sha256(proof), 'hex')",
    )
    .fetch_one(&a.harness.pool)
    .await
    .expect("one leased delivery");
    let callback = async |own: &str| {
        reqwest::Client::new()
            .post(format!("http://{own}/api/federation/exchange"))
            .json(&json!({"verify":{"from":bob.addr.to_string(), "to":own,
                "commitment":commitment, "challenge":"cd".repeat(32)}}))
            .send()
            .await
            .expect("callback answered")
            .status()
            .as_u16()
    };
    assert_eq!(callback(&old).await, 200);
    assert_eq!(
        alice.post(SETTINGS, &confirmed(&old, &new)).await,
        enabled(&new)
    );
    assert_eq!(callback(&old).await, 403);
    assert_eq!(callback(&new).await, 401);

    assert_eq!(
        count(&a, "SELECT count(*) FROM croffle.federation_outbox").await,
        0
    );
    let mine = alice.get(SOCIAL).await;
    assert!(!has(&mine, bob));
    assert_eq!(contact(&mine, &carol)["sharing"], json!([{"bot_id":scout}]));
    assert!(!has(&carol.get(SOCIAL).await, bob));
    assert_eq!(
        count(&a, "SELECT count(*) FROM croffle.bot_shares").await,
        1,
        "only the grant to Carol remains"
    );
    carol
        .post(PEOPLE, &send(local, None, "Just us", false))
        .await;
    let post = send(hosted, None, "Too late", false);
    alice.deny(PEOPLE, &post).await;
    let closed = async || {
        let view = alice.get(PEOPLE).await;
        assert_eq!(room(&view, local)["status"], "active");
        for (id, texts) in [(hosted, vec!["Hello", unsent]), (joined, vec!["Hi"])] {
            let chat = room(&view, id);
            assert_eq!(chat["status"], "closed");
            let messages = chat["messages"].as_array().expect("messages");
            assert!(messages.iter().map(|m| &m["text"]).eq(texts));
        }
    };
    closed().await;

    // Nobody told the peer. It keeps the old contact and its open chats, but
    // nothing it sends to the old name is accepted.
    a.tick().await;
    let stale = bob.get(SOCIAL).await;
    assert_eq!(contact(&stale, alice)["relation"], "friend");
    bob.post(PEOPLE, &send(joined, None, "Anyone?", false))
        .await;
    b.tick().await;
    assert!(
        count(
            &b,
            "SELECT count(*) FROM croffle.federation_outbox WHERE attempts > 0"
        )
        .await
            > 0
    );
    closed().await;

    // A request under the new name neither takes over nor replaces what is
    // left of the old one, and it does not stay stuck here either.
    let to_bob = format!("bob@{}", bob.addr);
    alice.post(SOCIAL, &request(&to_bob)).await;
    exchange(&a, &b).await;
    assert_eq!(bob.get(SOCIAL).await, stale);
    bob.post(SOCIAL, &request(&format!("alice@{new}"))).await;
    exchange(&b, &a).await;
    assert!(!has(&alice.get(SOCIAL).await, bob));
    assert_eq!(bob.get(SOCIAL).await, stale);

    bob.post(SOCIAL, &action("remove", alice)).await;
    befriend(&a, &b, &to_bob).await;
    let again = bob.get(SOCIAL).await;
    assert_eq!(contact(&again, alice)["username"], format!("alice@{new}"));
    assert_eq!(contact(&again, alice)["bots"], json!([]));
    let next = &bob.post(SOCIAL, &fresh(alice)).await["room"];
    exchange(&b, &a).await;
    alice.post(PEOPLE, &send(next, None, "Moved", false)).await;
    exchange(&a, &b).await;
    assert_eq!(
        room(&bob.get(PEOPLE).await, next)["messages"][0]["text"],
        "Moved"
    );
    closed().await;

    // Back to the old name: Bob's engine still holds deliveries for it, from
    // friendships and chats that no longer exist on this side.
    alice.post(SETTINGS, &confirmed(&new, &old)).await;
    bob.post(SOCIAL, &action("remove", alice)).await;
    retry_now(&b).await;
    b.tick().await;
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM croffle.federation_outbox WHERE domain = $1"
        )
        .bind(&old)
        .fetch_one(&b.harness.pool)
        .await
        .expect("deliveries to the old name"),
        0
    );
    assert!(!has(&alice.get(SOCIAL).await, bob));
    closed().await;
    befriend(&b, &a, &format!("alice@{old}")).await;
    let latest = &alice.post(SOCIAL, &fresh(bob)).await["room"];
    alice.post(PEOPLE, &send(latest, None, "Back", false)).await;
    exchange(&a, &b).await;
    assert_eq!(
        room(&bob.get(PEOPLE).await, latest)["messages"][0]["text"],
        "Back"
    );
    server.stop().await;
    a.finish().await;
    b.finish().await;
}

#[tokio::test]
async fn a_delivery_verified_before_the_change_is_not_accepted_after_it() {
    let a = Engine::new("alice").await;
    let b = Engine::new("bob").await;
    let (alice, bob) = (&a.owner, &b.owner);
    // Bob's engine holds the callback until the domain has changed.
    let gate = Arc::new((Notify::new(), Notify::new()));
    let held = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let router = http::router(b.state.clone()).layer(middleware::from_fn({
        let (gate, held) = (gate.clone(), held.clone());
        move |req: Request, next: Next| {
            let (gate, held) = (gate.clone(), held.clone());
            async move {
                let (parts, body) = req.into_parts();
                let bytes = to_bytes(body, 1024 * 1024).await.expect("request body");
                let verify = bytes.starts_with(br#"{"verify""#);
                let response = next
                    .run(Request::from_parts(parts, Body::from(bytes)))
                    .await;
                if verify && held.swap(false, std::sync::atomic::Ordering::SeqCst) {
                    gate.0.notify_one();
                    gate.1.notified().await;
                }
                response
            }
        }
    }));
    let front = TestServer::serve(router, IngressPolicy::default()).await;
    let peer = front.addr().to_string();
    a.enable().await;
    bob.post(SETTINGS, &enabled(&peer)).await;
    befriend(&a, &b, &format!("bob@{peer}")).await;
    let id = &alice.post(SOCIAL, &fresh(bob)).await["room"];
    exchange(&a, &b).await;

    let server = listener(&a).await;
    let (old, new) = (alice.addr.to_string(), server.addr().to_string());
    bob.post(PEOPLE, &send(id, None, "In flight", false)).await;
    held.store(true, std::sync::atomic::Ordering::SeqCst);
    tokio::join!(b.tick(), async {
        gate.0.notified().await;
        alice.post(SETTINGS, &confirmed(&old, &new)).await;
        gate.1.notify_one();
    });
    let view = alice.get(PEOPLE).await;
    assert_eq!(room(&view, id)["status"], "closed");
    assert_eq!(room(&view, id)["messages"], json!([]));
    assert!(!has(&alice.get(SOCIAL).await, bob));
    server.stop().await;
    front.stop().await;
    a.finish().await;
    b.finish().await;
}

#[tokio::test]
async fn a_chat_left_to_local_people_survives_only_on_the_engine_that_orders_it() {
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
    let group = |others: [&Device; 2]| {
        json!({"op":"chat", "fresh":true, "title":"Plans", "bot_id":null,
               "members":others.map(|p| json!({"user":p.user, "bot_id":null}))})
    };
    let ours = &alice.post(SOCIAL, &group([bob, &carol])).await["room"];
    let theirs = &bob.post(SOCIAL, &group([alice, &carol])).await["room"];
    exchange(&a, &b).await;
    exchange(&b, &a).await;
    for id in [ours, theirs] {
        bob.post(PEOPLE, &json!({"op":"close", "room":id})).await;
    }
    exchange(&b, &a).await;
    let view = carol.get(PEOPLE).await;
    for id in [ours, theirs] {
        assert_eq!(room(&view, id)["status"], "active");
        assert_eq!(member(room(&view, id), bob)["left_after"], 0);
    }

    let server = listener(&a).await;
    let (old, new) = (alice.addr.to_string(), server.addr().to_string());
    assert_eq!(
        parsed(alice.write(SETTINGS, &change(&old, &new)).await, 409),
        json!({"error":"domain_in_use", "friends":2, "requests":0, "chats":1})
    );
    alice.post(SETTINGS, &confirmed(&old, &new)).await;
    carol
        .post(PEOPLE, &send(ours, None, "Still on", false))
        .await;
    carol
        .deny(PEOPLE, &send(theirs, None, "Still on", false))
        .await;
    a.tick().await;
    let view = alice.get(PEOPLE).await;
    assert_eq!(room(&view, ours)["messages"][0]["text"], "Still on");
    assert_eq!(room(&view, theirs)["status"], "closed");
    server.stop().await;
    a.finish().await;
    b.finish().await;
}
