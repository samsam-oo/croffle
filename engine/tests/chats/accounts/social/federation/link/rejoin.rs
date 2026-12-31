//! Coming back to a chat with people on several servers, and more than eight
//! people in one.

use super::super::super::expand::{expand, seat};
use super::super::super::rejoin::close;
use super::super::super::room_log::{chat, expect_document, rows};
use super::*;

/// Everyone of `room` has the same posts, and their chats have them too.
async fn settled(nodes: &[&Node], room: &Value, count: usize) {
    for node in nodes {
        until("the posts", async || node.texts(room).await.len() == count).await;
        node.owner().get(PEOPLE).await;
        assert_eq!(people::log::settle(&node.engine.state).await, Ok(true));
    }
}

/// `person` of another server and the owner of `node` become friends.
pub(super) async fn acquaint(node: &Node, person: &Device, home: &Node, username: &str) {
    let address = format!("{username}@{}", node.domain());
    person.post(SOCIAL, &request(&address)).await;
    rounds(&[home, node]).await;
    node.owner().post(SOCIAL, &action("accept", person)).await;
    rounds(&[node, home]).await;
}

/// What the server of `node` is known to support without `feature`.
async fn forget(node: &Node, feature: &str) {
    sqlx::query("UPDATE croffle.federation_sent SET features = array_remove(features, $1)")
        .bind(feature)
        .execute(&node.engine.harness.pool)
        .await
        .expect("an older server");
}

async fn remember(node: &Node, feature: &str) {
    sqlx::query("UPDATE croffle.federation_sent SET features = features || $1::text")
        .bind(feature)
        .execute(&node.engine.harness.pool)
        .await
        .expect("an updated server");
}

async fn status(node: &Node, person: &Device, room: &Value) -> Value {
    node.engine.tick().await;
    let view = person.get(PEOPLE).await;
    view["rooms"]
        .as_array()
        .expect("rooms")
        .iter()
        .find(|local| local["room"]["id"] == *room)
        .map_or(Value::Null, |local| local["room"]["status"].clone())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn someone_on_another_server_comes_back_to_a_chat_that_went_on_without_it() {
    let (mut a, mut b) = pair().await;
    let carol = a.owner().invite("carol").await;
    friends(a.owner(), &carol, "carol").await;
    acquaint(&b, &carol, &a, "bob").await;
    let [guide, maps] = bots(b.owner(), ["Guide", "Maps"]).await;
    for friend in [a.owner(), &carol] {
        let bots = grant(friend, &[&guide, &maps]);
        b.owner().post(SOCIAL, &bots).await;
    }
    a.run();
    b.run();
    linked(&a, &b).await;
    let mut trip = fresh(b.owner());
    trip["members"][0]["bot_id"] = guide.clone();
    trip["members"]
        .as_array_mut()
        .expect("members")
        .push(json!({"user":carol.user, "bot_id":null}));
    // Each friend gets them in deliveries of their own.
    for friend in [a.owner(), &carol] {
        until("the bots are shared", async || {
            let view = friend.get(SOCIAL).await;
            contact(&view, b.owner())["bots"]
                .as_array()
                .is_some_and(|bots| bots.len() == 2)
        })
        .await;
    }
    let id = &a.owner().post(SOCIAL, &trip).await["room"];
    a.say(id, "Hello").await;
    until("the chat", async || b.texts(id).await.len() == 1).await;
    let question = send(id, Some(b.owner()), "Guide?", false);
    a.owner().post(PEOPLE, &question).await;
    until("the question", async || b.texts(id).await.len() == 2).await;
    settled(&[&a, &b], id, 2).await;
    let pool = &b.engine.harness.pool;
    let before = chat(pool, id).await.expect("shown").id;

    b.owner().post(PEOPLE, &close(id)).await;
    until("he left", async || {
        status(&b, b.owner(), id).await == "closed"
    })
    .await;
    a.say(id, "@bob gone?").await;
    a.rename(id, "Without Bob").await;
    let known = [seat(a.owner(), &[]), seat(&carol, &[])];
    let with = |bots: &[&Value]| {
        [
            seat(a.owner(), &[]),
            seat(&carol, &[]),
            seat(b.owner(), bots),
        ]
    };
    // An older server takes nobody back, and the answer names whose it is.
    forget(&a, "rejoin").await;
    let refused = a
        .owner()
        .write(SOCIAL, &expand(id, &known, &with(&[])))
        .await;
    assert_eq!(refused.status, 409);
    let refusal: Value = serde_json::from_str(&refused.body).expect("reason");
    assert_eq!(refusal, json!({"error":"old_server", "people":["bob"]}));
    a.say(id, "Later then").await;
    remember(&a, "rejoin").await;

    carol
        .post(SOCIAL, &expand(id, &known, &with(&[&maps])))
        .await;
    until("he is back", async || {
        status(&b, b.owner(), id).await == "active"
    })
    .await;
    settled(&[&a, &b], id, 5).await;
    let view = b.owner().get(PEOPLE).await;
    let timeline = super::room(&view, id);
    assert_eq!(timeline["title"], "Without Bob");
    let me = member(timeline, b.owner());
    assert_eq!(
        (&me["bot"], &me["joined_after"]),
        (&json!("Maps"), &json!(5))
    );
    assert_eq!(me["earlier"][0]["bots"][0]["id"], guide);
    assert_eq!(timeline["messages"][1]["target_bot"], guide);
    assert_eq!(b.owner().get("/api/inbox").await["items"], json!([]));
    let shown = chat(pool, id).await.expect("shown again");
    assert_eq!((shown.id, shown.archived), (before, false));
    assert_eq!(shown.history_end, 5);
    expect_document(&rows(pool, id, false).await, &view, id);

    b.say(id, "Back").await;
    settled(&[&a, &b], id, 6).await;
    b.owner().post(PEOPLE, &close(id)).await;
    until("he left again", async || {
        status(&b, b.owner(), id).await == "closed"
    })
    .await;
    a.say(id, "Bye").await;
    settled(&[&a], id, 7).await;
    settled(&[&b], id, 6).await;
    let view = a.owner().get(PEOPLE).await;
    assert_eq!(super::room(&view, id)["status"], "active");
    a.finish().await;
    b.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_server_that_stayed_in_the_chat_takes_its_own_person_back() {
    let (mut a, mut b) = pair().await;
    let dave = b.owner().invite("dave").await;
    friends(b.owner(), &dave, "dave").await;
    acquaint(&a, &dave, &b, "alice").await;
    a.run();
    b.run();
    linked(&a, &b).await;
    let mut trip = fresh(b.owner());
    trip["members"]
        .as_array_mut()
        .expect("members")
        .push(json!({"user":dave.user, "bot_id":null}));
    let id = &a.owner().post(SOCIAL, &trip).await["room"];
    b.engine.tick().await;
    a.say(id, "Hello").await;
    settled(&[&a, &b], id, 1).await;
    for round in 1..=2 {
        b.owner().post(PEOPLE, &close(id)).await;
        until("he left", async || {
            status(&b, b.owner(), id).await == "closed"
        })
        .await;
        dave.post(PEOPLE, &send(id, None, "Come back", false)).await;
        settled(&[&a, &b], id, 2 * round).await;
        let known = [seat(a.owner(), &[]), seat(&dave, &[])];
        let all = [seat(a.owner(), &[]), seat(&dave, &[]), seat(b.owner(), &[])];
        // By someone whose server does not order the chat.
        dave.post(SOCIAL, &expand(id, &known, &all)).await;
        until("he is back", async || {
            status(&b, b.owner(), id).await == "active"
        })
        .await;
        b.say(id, "Here").await;
        settled(&[&a, &b], id, 2 * round + 1).await;
        for (node, viewer) in [(&a, a.owner()), (&b, &dave), (&b, b.owner())] {
            node.engine.tick().await;
            let view = viewer.get(PEOPLE).await;
            let me = member(super::room(&view, id), b.owner());
            assert_eq!(me["earlier"].as_array().expect("left").len(), round);
        }
    }
    a.finish().await;
    b.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_ninth_person_needs_a_new_version_on_every_server() {
    let (mut a, mut b) = pair().await;
    let mut locals = Vec::new();
    for n in 1..=8 {
        locals.push(a.owner().invite(&format!("person{n}")).await);
    }
    a.sql(
        "INSERT INTO croffle.friends (left_id, right_id, requested_by, accepted) \
         SELECT a.id, b.id, a.id, true FROM croffle.users a JOIN croffle.users b \
             ON a.id COLLATE \"C\" < b.id COLLATE \"C\"",
    )
    .await;
    for person in &locals {
        let address = format!("bob@{}", b.domain());
        person.post(SOCIAL, &request(&address)).await;
    }
    rounds(&[&a, &b]).await;
    for person in &locals {
        b.owner().post(SOCIAL, &action("accept", person)).await;
    }
    rounds(&[&b, &a]).await;
    a.run();
    b.run();
    linked(&a, &b).await;
    let mut trip = fresh(b.owner());
    let members = trip["members"].as_array_mut().expect("members");
    members.extend(
        locals[..6]
            .iter()
            .map(|person| json!({"user":person.user, "bot_id":null})),
    );
    let id = &a.owner().post(SOCIAL, &trip).await["room"];
    a.say(id, "Eight").await;
    settled(&[&a, &b], id, 1).await;
    let seats = |count: usize| {
        let mut seats = vec![seat(a.owner(), &[]), seat(b.owner(), &[])];
        seats.extend(locals[..count].iter().map(|person| seat(person, &[])));
        seats
    };
    forget(&a, "large_rooms").await;
    for change in [expand(id, &seats(6), &seats(7)), {
        let mut crowd = trip.clone();
        let members = crowd["members"].as_array_mut().expect("members");
        members.push(json!({"user":locals[6].user, "bot_id":null}));
        crowd
    }] {
        let refused = a.owner().write(SOCIAL, &change).await;
        assert_eq!(refused.status, 409);
        let refusal: Value = serde_json::from_str(&refused.body).expect("reason");
        assert_eq!(refusal, json!({"error":"old_server", "people":["bob"]}));
    }
    remember(&a, "large_rooms").await;
    locals[0]
        .post(SOCIAL, &expand(id, &seats(6), &seats(8)))
        .await;
    until("ten people", async || {
        b.engine.tick().await;
        let view = b.owner().get(PEOPLE).await;
        super::room(&view, id)["members"]
            .as_array()
            .is_some_and(|members| members.len() == 10)
    })
    .await;
    locals[7].post(PEOPLE, &send(id, None, "Ten", false)).await;
    b.say(id, "Welcome").await;
    settled(&[&a, &b], id, 3).await;
    locals[2].post(PEOPLE, &close(id)).await;
    b.say(id, "One less").await;
    settled(&[&a, &b], id, 4).await;
    a.finish().await;
    b.finish().await;
}
