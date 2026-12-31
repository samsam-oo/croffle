//! People who left a group chat and are invited again, and chats of more than
//! eight people, on one engine.

use croffle_engine::people::{self, log};

use super::expand::{expand, expect_roster, seat};
use super::room_log::{chat, expect_document, rows, workspace};
use super::*;

pub(super) fn close(room: &Value) -> Value {
    json!({"op":"close", "room":room})
}

/// A group chat of `me` with `others`, without bots.
fn group(others: &[&Device]) -> Value {
    let members: Vec<Value> = others
        .iter()
        .map(|person| json!({"user":person.user, "bot_id":null}))
        .collect();
    json!({"op":"chat", "fresh":true, "title":"Trip", "bot_id":null, "members":members})
}

/// `count` people of whom all are friends, the owner first. An engine takes 16.
pub(super) async fn crowd(harness: &Harness, count: usize) -> Vec<Device> {
    let mut people = vec![Device::owner(harness).await];
    for n in 1..count {
        let person = people[0].invite(&format!("person{n}")).await;
        people.push(person);
        // So many never pair from one address in one minute.
        sqlx::query("DELETE FROM croffle.pair_attempts")
            .execute(&harness.pool)
            .await
            .expect("another minute");
    }
    sqlx::query(
        "INSERT INTO croffle.friends (left_id, right_id, requested_by, accepted) \
         SELECT a.id, b.id, a.id, true FROM croffle.users a JOIN croffle.users b \
             ON a.id COLLATE \"C\" < b.id COLLATE \"C\"",
    )
    .execute(&harness.pool)
    .await
    .expect("friends");
    people
}

#[tokio::test]
async fn whoever_comes_back_reads_what_they_missed_as_history_and_can_leave_again() {
    let (harness, _fakes, state) = answers::with_worker().await;
    // Only the bots of the owner's workspace work here.
    let (bob, alice, carol) = trio(&harness).await;
    let [guide, maps] = bots(&bob, ["Guide", "Maps"]).await;
    for friend in [&alice, &carol] {
        bob.post(SOCIAL, &grant(friend, &[&guide, &maps])).await;
    }
    let mut trip = group(&[&bob, &carol]);
    trip["members"][0]["bot_id"] = guide.clone();
    let id = &alice.post(SOCIAL, &trip).await["room"];
    alice
        .post(PEOPLE, &send(id, Some(&bob), "Which way?", false))
        .await;
    people::tick(&state).await.expect("Guide answers");
    bob.post(PEOPLE, &send(id, None, "Off for a while", false))
        .await;
    alice
        .post(PEOPLE, &send(id, Some(&bob), "Too late?", false))
        .await;
    let bobs = workspace(&harness, &bob, &bob);
    bob.get(PEOPLE).await;
    let before = chat(&bobs, id).await.expect("shown");
    bob.post(PEOPLE, &close(id)).await;
    bob.get(PEOPLE).await;
    assert!(chat(&bobs, id).await.expect("kept").archived);
    carol
        .post(PEOPLE, &send(id, None, "@owner are you there?", false))
        .await;
    let known = [seat(&alice, &[]), seat(&carol, &[])];

    // Nobody can bring back someone who is no friend of all any more.
    let with = |bots: &[&Value]| [seat(&alice, &[]), seat(&carol, &[]), seat(&bob, bots)];
    alice.post(SOCIAL, &action("remove", &bob)).await;
    carol.deny(SOCIAL, &expand(id, &known, &with(&[]))).await;
    bob.deny(SOCIAL, &expand(id, &known, &with(&[]))).await;
    friends(&alice, &bob, "owner").await;
    // The grants of that friendship went with it.
    carol
        .deny(SOCIAL, &expand(id, &known, &with(&[&maps])))
        .await;
    bob.post(SOCIAL, &grant(&alice, &[&maps])).await;
    carol
        .post(SOCIAL, &expand(id, &known, &with(&[&maps])))
        .await;
    expect_roster(&bob, id, &with(&[&maps])).await;

    let view = bob.get(PEOPLE).await;
    let timeline = room(&view, id);
    assert_eq!(timeline["status"], "active");
    let me = member(timeline, &bob);
    assert_eq!(me["bot"], "Maps");
    assert_eq!(me["joined_after"], 5);
    assert_eq!(
        me["earlier"],
        json!([{"joined_after":0, "left_after":4,
                "bots":[{"id":guide, "name":"Guide", "allow_bots":false}]}])
    );
    assert_eq!(timeline["messages"][4]["text"], "@owner are you there?");
    // The old questions name the bot that is gone.
    assert_eq!(timeline["messages"][0]["target_bot"], guide);
    assert_eq!(bob.get("/api/inbox").await["items"], json!([]));
    // One of Guide's answers is still in Alice's Inbox, by its name.
    assert!(alice.get("/api/inbox").await["items"].is_array());
    let shown = chat(&bobs, id).await.expect("shown again");
    assert_eq!(shown.id, before.id);
    assert_eq!((shown.archived, shown.history_end), (false, 5));

    // What was open when he left stays unanswered; Maps answers what is new.
    people::tick(&state).await.expect("nothing to answer");
    assert_eq!(
        room(&bob.get(PEOPLE).await, id)["messages"],
        timeline["messages"]
    );
    carol
        .post(PEOPLE, &send(id, Some(&bob), "And now?", false))
        .await;
    people::tick(&state).await.expect("Maps answers");
    bob.post(PEOPLE, &send(id, None, "Back", false)).await;
    let view = alice.get(PEOPLE).await;
    let messages = room(&view, id)["messages"].as_array().expect("messages");
    assert_eq!(messages.len(), 8);
    assert_eq!(messages[6]["reply_to"], messages[5]["id"]);
    let bots_of = |rows: &[super::room_log::Row]| {
        let bots = rows.iter().map(super::room_log::Row::author_bot);
        bots.filter(|bot| *bot != 0)
            .map(|bot| json!(bot))
            .collect::<Vec<_>>()
    };
    let check = async |people: &[&Device]| {
        for viewer in people {
            let view = viewer.get(PEOPLE).await;
            let pool = workspace(&harness, &bob, viewer);
            let copy = rows(&pool, id, false).await;
            expect_document(&copy, &view, id);
            assert_eq!(bots_of(&copy), [guide.clone(), maps.clone()]);
        }
        assert_eq!(log::settle(&state).await, Ok(true));
    };
    check(&[&alice, &bob, &carol]).await;

    // Left and back again before anyone looked, without a bot.
    bob.post(PEOPLE, &close(id)).await;
    alice
        .post(PEOPLE, &send(id, None, "@owner again?", false))
        .await;
    alice.post(SOCIAL, &expand(id, &known, &with(&[]))).await;
    let view = bob.get(PEOPLE).await;
    let me = member(room(&view, id), &bob);
    assert_eq!(me["earlier"].as_array().expect("both").len(), 2);
    assert_eq!(me["earlier"][1]["bots"][0]["id"], maps);
    assert_eq!(me["bot"], Value::Null);
    assert_eq!(bob.get("/api/inbox").await["items"], json!([]));
    assert_eq!(
        chat(&bobs, id).await.expect("shown").history_end,
        9,
        "nothing of the gap is news"
    );
    alice
        .post(PEOPLE, &send(id, None, "@owner welcome", false))
        .await;
    let inbox = bob.get("/api/inbox").await;
    assert_eq!(inbox["items"].as_array().expect("items").len(), 1);
    check(&[&alice, &bob, &carol]).await;
    bob.post(PEOPLE, &close(id)).await;
    bob.deny(PEOPLE, &send(id, None, "Gone", false)).await;
    carol.post(PEOPLE, &send(id, None, "Bye", false)).await;
    check(&[&alice, &carol]).await;
    let left = bob.get(PEOPLE).await;
    assert_eq!(room(&left, id)["status"], "closed");
    assert_eq!(
        room(&left, id)["messages"].as_array().expect("kept").len(),
        10
    );
    drop(state);
    finish(harness).await;
}

#[tokio::test]
async fn a_chat_takes_more_than_eight_people_who_come_and_go() {
    let (harness, _fakes, state) = answers::with_worker().await;
    let people = crowd(&harness, 16).await;
    let everyone: Vec<&Device> = people.iter().collect();
    let seats = |people: &[&Device]| people.iter().map(|p| seat(p, &[])).collect::<Vec<_>>();
    let owner = everyone[0];
    let id = &owner.post(SOCIAL, &group(&everyone[1..9])).await["room"];
    owner.post(PEOPLE, &send(id, None, "Nine", false)).await;
    let nine = seats(&everyone[..9]);
    everyone[8]
        .post(SOCIAL, &expand(id, &nine, &seats(&everyone)))
        .await;
    everyone[15]
        .post(PEOPLE, &send(id, None, "@person1 all here", false))
        .await;
    for person in &everyone {
        let view = person.get(PEOPLE).await;
        let timeline = room(&view, id);
        assert_eq!(timeline["members"].as_array().expect("people").len(), 16);
        assert_eq!(timeline["messages"][1]["text"], "@person1 all here");
    }
    let inbox = everyone[1].get("/api/inbox").await;
    assert_eq!(inbox["items"][0]["kind"], "mention", "{inbox}");
    for gone in [3, 5] {
        everyone[gone].post(PEOPLE, &close(id)).await;
    }
    let mut now = everyone.clone();
    now.retain(|person| ![&everyone[3].user, &everyone[5].user].contains(&&person.user));
    let known = seats(&now);
    now.push(everyone[3]);
    owner.post(SOCIAL, &expand(id, &known, &seats(&now))).await;
    everyone[3]
        .post(PEOPLE, &send(id, None, "Back", false))
        .await;
    everyone[5]
        .deny(PEOPLE, &send(id, None, "Me too?", false))
        .await;
    let view = everyone[15].get(PEOPLE).await;
    let timeline = room(&view, id);
    assert_eq!(timeline["messages"][2]["author"], everyone[3].user);
    assert_eq!(member(timeline, everyone[5])["left_after"], 2);
    assert_eq!(log::settle(&state).await, Ok(true));
    drop(state);
    finish(harness).await;
}
