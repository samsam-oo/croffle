//! Long chats: the latest messages are kept apart from those before them, and
//! nobody can tell from what they read or do.

use croffle_engine::db::PgPool;
use croffle_engine::people::{self, log};

use super::edits::{delete, edit, post_id, react};
use super::expand::{expand, seat};
use super::rejoin::{close, crowd};
use super::room_log::{expect_document, rows, workspace};
use super::*;

pub(super) mod upgrade;

/// How many messages of `room` are kept apart in the copy at `pool`.
async fn past(pool: &PgPool, room: &Value) -> i32 {
    sqlx::query_scalar("SELECT past_count FROM croffle.people_rooms WHERE id = $1")
        .bind(room.as_str())
        .fetch_one(pool)
        .await
        .expect("the copy")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_long_chat_reads_and_takes_everything_as_a_short_one() {
    let (harness, _fakes, state) = answers::with_worker().await;
    let (alice, bob, carol) = trio(&harness).await;
    let [guide] = bots(&alice, ["Guide"]).await;
    for friend in [&bob, &carol] {
        alice.post(SOCIAL, &grant(friend, &[&guide])).await;
    }
    let chat = json!({"op":"chat", "fresh":true, "title":"Trip", "bot_id":guide, "members":[
        {"user":bob.user, "bot_id":null}, {"user":carol.user, "bot_id":null}]});
    let id = &alice.post(SOCIAL, &chat).await["room"];
    bob.post(PEOPLE, &send(id, None, "First", false)).await;
    bob.post(PEOPLE, &send(id, None, "Second", false)).await;
    let first = post_id(&bob, id, 0).await;
    let second = post_id(&bob, id, 1).await;
    sqlx::query(
        "UPDATE croffle.local_rooms SET timeline = jsonb_set(timeline, '{messages}', \
             (timeline->'messages') || (SELECT jsonb_agg(jsonb_build_object( \
                 'id', lpad(to_hex(n), 32, '0'), 'author', $2::text, 'kind', 'message', \
                 'target', NULL, 'reply_to', NULL, 'text', 'Talk ' || n, 'via_bot', false, \
                 'sent_at', 1700000000000 + n) ORDER BY n) FROM generate_series(1, 250) n)) \
         WHERE id = $1",
    )
    .bind(id.as_str())
    .bind(&bob.user)
    .execute(&harness.pool)
    .await
    .expect("a long talk");

    let everyone = [&alice, &bob, &carol];
    let check = async |people: &[&Device], count: usize| {
        for viewer in people {
            let view = viewer.get(PEOPLE).await;
            let messages = room(&view, id)["messages"].as_array().expect("messages");
            assert_eq!(messages.len(), count);
            let pool = workspace(&harness, &alice, viewer);
            assert!(past(&pool, id).await > 100);
            // A deleted post is in the document only.
            let read = rows(&pool, id, false).await;
            let deleted = messages.iter().filter(|m| m["kind"] == "delete").count();
            assert_eq!(read.len(), count - deleted);
            if deleted == 0 {
                expect_document(&read, &view, id);
            }
        }
        assert_eq!(log::settle(&state).await, Ok(true));
    };
    check(&everyone, 252).await;

    carol
        .post(PEOPLE, &send(id, None, "@bob look", false))
        .await;
    let inbox = bob.get("/api/inbox").await;
    assert_eq!(inbox["items"][0]["kind"], "mention", "{inbox}");
    // What reaches back to the first messages.
    let mut quoting = send(id, None, "About that", false);
    quoting["quote"] = first.clone();
    carol.post(PEOPLE, &quoting).await;
    carol.post(PEOPLE, &react(id, &first, "👍", true)).await;
    bob.post(PEOPLE, &edit(id, &first, "First, corrected"))
        .await;
    bob.post(PEOPLE, &delete(id, &second)).await;
    carol.deny(PEOPLE, &edit(id, &first, "Not hers")).await;
    check(&everyone, 257).await;
    let view = alice.get(PEOPLE).await.to_string();
    assert!(!view.contains("\"Second\""));

    bob.post(PEOPLE, &send(id, Some(&alice), "Which way?", false))
        .await;
    people::tick(&state).await.expect("Guide answers");
    check(&everyone, 259).await;

    // Enough posts for the latest ones to move once more.
    for n in 0..140 {
        let text = format!("More {n}");
        everyone[n % 3]
            .post(PEOPLE, &send(id, None, &text, false))
            .await;
    }
    check(&everyone, 399).await;
    assert!(past(&harness.pool, id).await > 300);

    carol.post(PEOPLE, &close(id)).await;
    let left = carol.get(PEOPLE).await;
    assert_eq!(room(&left, id)["status"], "closed");
    let kept = room(&left, id)["messages"].as_array().expect("kept").len();
    assert_eq!(kept, 399);
    bob.post(PEOPLE, &send(id, None, "@carol?", false)).await;
    let known = [seat(&alice, &[&guide]), seat(&bob, &[])];
    let back = [seat(&alice, &[&guide]), seat(&bob, &[]), seat(&carol, &[])];
    alice.post(SOCIAL, &expand(id, &known, &back)).await;
    let view = carol.get(PEOPLE).await;
    assert_eq!(member(room(&view, id), &carol)["joined_after"], 400);
    assert_eq!(carol.get("/api/inbox").await["items"], json!([]));
    carol.post(PEOPLE, &send(id, None, "Back", false)).await;
    check(&everyone, 401).await;

    // The document is whole without the log.
    log::set_in_log(&harness.pool, false).await.expect("off");
    bob.post(PEOPLE, &send(id, None, "Without", false)).await;
    let view = alice.get(PEOPLE).await;
    let messages = room(&view, id)["messages"].as_array().expect("messages");
    assert_eq!(
        (messages.len(), &messages[401]["text"]),
        (402, &json!("Without"))
    );
    drop(state);
    finish(harness).await;
}

/// A post of a member's workspace needs a second connection of the same pool.
#[tokio::test(flavor = "multi_thread")]
async fn posts_of_everyone_at_once_are_all_taken() {
    let (harness, _fakes, state) = answers::with_worker().await;
    let people = crowd(&harness, 8).await;
    let members: Vec<Value> = people[1..]
        .iter()
        .map(|person| json!({"user":person.user, "bot_id":null}))
        .collect();
    let chat = json!({"op":"chat", "fresh":true, "title":"Busy", "bot_id":null, "members":members});
    let id = &people[0].post(SOCIAL, &chat).await["room"];
    let posts = (0..64).map(|n| {
        let body = send(id, None, &format!("Post {n}"), false);
        let person = &people[n % people.len()];
        async move { person.write(PEOPLE, &body).await.status }
    });
    let answers = futures_util::future::join_all(posts).await;
    assert!(answers.iter().all(|status| *status == 200), "{answers:?}");
    let view = people[7].get(PEOPLE).await;
    let messages = room(&view, id)["messages"].as_array().expect("messages");
    assert_eq!(messages.len(), 64);
    drop(state);
    finish(harness).await;
}
