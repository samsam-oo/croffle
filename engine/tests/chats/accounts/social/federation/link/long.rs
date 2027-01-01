//! Long chats between servers of which only one has split them yet.

use super::super::super::long::upgrade::{TALK, parted, rejoin_messages, talk};
use super::super::super::rejoin::close;
use super::rejoin::acquaint;
use super::*;

/// The whole ordered document of `node`, or null before the room arrives there.
async fn messages(node: &Node, room: &Value) -> Value {
    sqlx::query_scalar(
        "SELECT croffle.room_document(timeline, past)->'messages' \
         FROM croffle.local_rooms WHERE id = $1",
    )
    .bind(room.as_str())
    .fetch_optional(&node.engine.harness.pool)
    .await
    .expect("the document")
    .unwrap_or_default()
}

/// Both have the same `count` messages in the same places.
async fn agree(a: &Node, b: &Node, room: &Value, count: usize) {
    until("the same messages", async || {
        let (here, there) = (messages(a, room).await, messages(b, room).await);
        here.as_array().is_some_and(|all| all.len() == count) && here == there
    })
    .await;
    for node in [a, b] {
        node.owner().get(PEOPLE).await;
        assert_eq!(people::log::settle(&node.engine.state).await, Ok(true));
    }
}

/// The same long history on both servers, all of it delivered.
async fn long(a: &Node, b: &Node, room: &Value) {
    for node in [a, b] {
        talk(&node.engine.harness.pool, room, a.owner()).await;
    }
    sqlx::query(
        "UPDATE croffle.room_peers p SET queued = r.last_seq FROM croffle.local_rooms r \
         WHERE r.id = p.room AND p.room = $1",
    )
    .bind(room.as_str())
    .execute(&a.engine.harness.pool)
    .await
    .expect("delivered");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn numbers_stay_equal_while_only_one_server_has_split_a_long_chat() {
    let (mut a, mut b) = pair().await;
    let carol = a.owner().invite("carol").await;
    friends(a.owner(), &carol, "carol").await;
    acquaint(&b, &carol, &a, "bob").await;
    a.run();
    b.run();
    linked(&a, &b).await;
    let mut trip = fresh(b.owner());
    let members = trip["members"].as_array_mut().expect("members");
    members.push(json!({"user":carol.user, "bot_id":null}));
    let id = &a.owner().post(SOCIAL, &trip).await["room"];
    a.say(id, "Hello").await;
    let over = &a.owner().post(SOCIAL, &fresh(b.owner())).await["room"];
    a.say(over, "Hello").await;
    for room in [id, over] {
        agree(&a, &b, room, 1).await;
    }
    a.crash().await;
    b.crash().await;
    for room in [id, over] {
        long(&a, &b, room).await;
    }
    a.run();
    b.run();
    let mut quoting = send(id, None, "About that", false);
    quoting["quote"] = messages(&b, id).await[0]["id"].clone();
    b.owner().get(PEOPLE).await;
    b.owner().post(PEOPLE, &quoting).await;
    agree(&a, &b, id, TALK + 2).await;
    carol.post(PEOPLE, &close(id)).await;
    b.owner().post(PEOPLE, &close(over)).await;
    let left = async |node: &Node| {
        node.owner().get(PEOPLE).await["rooms"]
            .as_array()
            .expect("rooms")
            .iter()
            .filter(|local| {
                local["room"]["status"] == "closed"
                    || local["room"]["members"]
                        .as_array()
                        .is_some_and(|all| all.iter().any(|m| m.get("left_after").is_some()))
            })
            .count()
    };
    for node in [&a, &b] {
        until("one left and one is over", async || left(node).await == 2).await;
    }

    // Two servers as they are after their upgrade.
    a.crash().await;
    b.crash().await;
    for node in [&a, &b] {
        rejoin_messages(&node.engine.harness.db).await;
        assert_eq!(parted(&node.engine.harness.pool, id).await, 0);
    }
    b.relay.online(false);
    a.run();
    a.say(id, "Split here").await;
    assert!(parted(&a.engine.harness.pool, id).await > 900);
    assert_eq!(parted(&b.engine.harness.pool, id).await, 0);
    b.say(id, "Not there").await;
    b.relay.online(true);
    b.run();
    agree(&a, &b, id, TALK + 4).await;
    assert!(parted(&b.engine.harness.pool, id).await > 900);

    // Each side once with a whole document against a split one.
    b.crash().await;
    rejoin_messages(&b.engine.harness.db).await;
    b.run();
    b.say(id, "Whole").await;
    agree(&a, &b, id, TALK + 5).await;
    a.crash().await;
    rejoin_messages(&a.engine.harness.db).await;
    a.run();
    b.say(id, "The other way").await;
    a.say(id, "Round").await;
    agree(&a, &b, id, TALK + 7).await;
    agree(&a, &b, over, TALK + 1).await;
    a.finish().await;
    b.finish().await;
}
