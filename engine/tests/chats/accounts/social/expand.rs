//! Expansion changes the audience of a live local chat, not its identity.

use croffle_engine::people;

use super::*;

pub(super) fn seat(person: &Device, bots: &[&Value]) -> Value {
    json!({"user":person.user, "bot_ids":bots})
}

fn roster(id: &Value) -> Value {
    json!({"op":"roster", "room":id})
}

pub(super) async fn expect_roster(viewer: &Device, id: &Value, expected: &[Value]) {
    let response = viewer.post(SOCIAL, &roster(id)).await;
    let members = response["members"].as_array().expect("local roster");
    assert_eq!(members.len(), expected.len());
    for member in expected {
        assert!(members.contains(member), "missing {member} in {response}");
    }
    assert_eq!(response, json!({"members":members}));
}

pub(super) fn expand(id: &Value, known: &[Value], members: &[Value]) -> Value {
    json!({"op":"expand", "room":id, "known":known, "members":members, "history":true})
}

#[tokio::test]
async fn a_non_starter_can_add_a_friend_and_a_lower_numbered_bot_to_the_same_history() {
    let (harness, _home, state) = answers::with_worker().await;
    let (alice, bob, carol) = trio(&harness).await;
    let [maps, guide] = bots(&alice, ["Maps", "Guide"]).await;
    alice.post(SOCIAL, &grant(&bob, &[&guide])).await;
    let mut original = dm(&alice);
    original["members"][0]["bot_id"] = guide.clone();
    original["title"] = json!("Trail plans");
    let opened = bob.post(SOCIAL, &original).await;
    let id = &opened["room"];
    let known = [seat(&bob, &[]), seat(&alice, &[&guide])];
    expect_roster(&alice, id, &known).await;
    bob.post(PEOPLE, &send(id, Some(&alice), "Which trail?", false))
        .await;
    people::tick(&state).await.expect("single bot reply");
    let before = bob.get(PEOPLE).await;
    let old = &room(&before, id)["messages"];
    assert_eq!(old[1]["kind"], "reply");

    let members = [
        seat(&carol, &[]),
        seat(&alice, &[&maps, &guide]),
        seat(&bob, &[]),
    ];
    let mut change = expand(id, &known, &members);
    change["members"][1]["bot_ids"] = json!([guide, maps]);
    assert_eq!(alice.post(SOCIAL, &change).await, json!({"room":id}));
    let social = alice.get(SOCIAL).await;
    assert_eq!(contact(&social, &bob)["sharing"], json!([{"bot_id":guide}]));
    assert_eq!(contact(&social, &carol)["sharing"], json!([]));
    assert_eq!(contact(&carol.get(SOCIAL).await, &alice)["bots"], json!([]));

    for viewer in [&bob, &carol] {
        expect_roster(viewer, id, &members).await;
        let view = viewer.get(PEOPLE).await;
        let timeline = room(&view, id);
        assert_eq!(timeline["title"], "Trail plans");
        let owner = member(timeline, &alice);
        assert_eq!(
            owner["bots"],
            json!([
                {"id":maps,"name":"Maps","allow_bots":false},
                {"id":guide,"name":"Guide","allow_bots":false}
            ])
        );
        let history = &timeline["messages"];
        for i in [0, 1] {
            assert_eq!(history[i]["id"], old[i]["id"]);
            assert_eq!(history[i]["text"], old[i]["text"]);
        }
        assert_eq!(history[0]["target_bot"], guide);
        assert_eq!(history[1]["author_bot"], guide);
        assert_eq!(history[1]["reply_to"], old[0]["id"]);
    }
    let mut ask = send(id, Some(&alice), "Where does it start?", false);
    ask["target_bot"] = maps.clone();
    carol.post(PEOPLE, &ask).await;
    people::tick(&state).await.expect("new bot reply");
    let after = bob.get(PEOPLE).await;
    let messages = &room(&after, id)["messages"];
    assert_eq!(messages[2]["author"], carol.user);
    assert_eq!(messages[3]["reply_to"], messages[2]["id"]);
    assert_eq!(messages[3]["author_bot"], maps);

    let fresh = &bob.post(SOCIAL, &original).await["room"];
    assert_ne!(fresh, id);
    assert_eq!(room(&bob.get(PEOPLE).await, fresh)["messages"], json!([]));
    // A grant made later in Friends applies to the room too. Revoking it
    // closes the expanded room but not the new DM that doesn't include Maps.
    alice.post(SOCIAL, &grant(&bob, &[&maps])).await;
    let updated = bob.get(PEOPLE).await;
    let owner = member(room(&updated, id), &alice);
    assert_eq!(owner["bots"][0]["id"], maps);
    assert_eq!(owner["bots"][0]["allow_bots"], false);
    alice.post(SOCIAL, &revoke(&bob, &maps)).await;
    carol.deny(PEOPLE, &ask).await;
    carol.deny(SOCIAL, &roster(id)).await;
    let closed = carol.get(PEOPLE).await;
    assert_eq!(room(&closed, id)["status"], "closed");
    assert_eq!(room(&closed, id)["messages"], *messages);
    bob.post(PEOPLE, &send(fresh, None, "Just us", false)).await;
    drop(state);
    finish(harness).await;
}

#[tokio::test]
async fn times_and_quotes_reach_whoever_joins_and_stop_for_whoever_leaves() {
    let (harness, _home) = start().await;
    let (alice, bob, carol) = trio(&harness).await;
    let id = &alice.post(SOCIAL, &dm(&bob)).await["room"];
    let start = now();
    alice
        .post(PEOPLE, &send(id, None, "Friday or Sunday?", false))
        .await;
    let view = bob.get(PEOPLE).await;
    let asked = &room(&view, id)["messages"][0]["id"];
    assert_eq!(copy(&view, id)["replies"], true);
    assert_eq!(copy(&view, id)["quotes"], json!({}));
    for unknown in [json!("ab".repeat(16)), json!("first"), Value::Null] {
        bob.deny(PEOPLE, &quoting(id, "Sunday", &unknown)).await;
    }
    // A post of another room is as unknown here as one that never was.
    let elsewhere = &bob.post(SOCIAL, &dm(&carol)).await["room"];
    bob.deny(PEOPLE, &quoting(elsewhere, "Sunday", asked)).await;
    bob.post(PEOPLE, &quoting(id, "Sunday", asked)).await;
    let before = alice.get(PEOPLE).await;
    let dated = times(&before, id);
    assert!(start <= dated[0] && dated[0] <= dated[1] && dated[1] <= now());
    let answer = room(&before, id)["messages"][1]["id"]
        .as_str()
        .expect("answer");
    let quotes = json!({(answer):asked});

    // Whoever joins later sees when the posts were sent, not when they joined.
    let known = [seat(&alice, &[]), seat(&bob, &[])];
    let members = [seat(&alice, &[]), seat(&bob, &[]), seat(&carol, &[])];
    alice.post(SOCIAL, &expand(id, &known, &members)).await;
    for viewer in [&alice, &bob, &carol] {
        let view = viewer.get(PEOPLE).await;
        assert_eq!(times(&view, id), dated);
        assert_eq!(copy(&view, id)["quotes"], quotes);
        assert_eq!(copy(&view, id)["replies"], true);
    }

    // The final copy is delivered only after the room has gone on.
    bob.post(PEOPLE, &json!({"op":"close","room":id})).await;
    carol
        .post(PEOPLE, &quoting(id, "Then without Bob", asked))
        .await;
    let left = bob.get(PEOPLE).await;
    assert_eq!(room(&left, id)["status"], "closed");
    assert_eq!(times(&left, id), dated);
    assert_eq!(copy(&left, id)["quotes"], quotes);
    assert_eq!(copy(&left, id)["replies"], false);
    let stayed = alice.get(PEOPLE).await;
    assert_eq!(times(&stayed, id)[..2], dated);
    let last = room(&stayed, id)["messages"][2]["id"]
        .as_str()
        .expect("later post");
    assert_eq!(copy(&stayed, id)["quotes"][last], *asked);
    finish(harness).await;
}

#[tokio::test]
async fn failed_expansion_grants_nothing_and_stale_consent_cannot_add_more() {
    let (harness, _home) = start().await;
    let alice = Device::owner(&harness).await;
    let bob = alice.invite("bob").await;
    let carol = alice.invite("carol").await;
    friends(&alice, &bob, "bob").await;
    friends(&alice, &carol, "carol").await;
    let [maps, notes] = bots(&alice, ["Maps", "Notes"]).await;
    repeat_ids(
        &harness.db,
        &[("bot_records", maps.as_i64().expect("bot ID"))],
    )
    .await;
    let [guide] = bots(&bob, ["Guide"]).await;
    assert_eq!(maps, guide);
    bob.post(SOCIAL, &grant(&alice, &[&guide])).await;
    let id = &alice.post(SOCIAL, &dm(&bob)).await["room"];
    let earlier = "@carol might join us.";
    alice.post(PEOPLE, &send(id, None, earlier, false)).await;
    let known = [seat(&alice, &[]), seat(&bob, &[])];
    let members = [
        seat(&alice, &[&maps]),
        seat(&bob, &[&guide]),
        seat(&carol, &[]),
    ];
    let change = expand(id, &known, &members);
    // A pending friendship with the other member is insufficient, even without bots.
    bob.post(SOCIAL, &request("carol")).await;
    let people = expand(
        id,
        &known,
        &[seat(&alice, &[]), seat(&bob, &[]), seat(&carol, &[])],
    );
    alice.deny(SOCIAL, &people).await;
    carol.post(SOCIAL, &action("accept", &bob)).await;
    carol.deny(SOCIAL, &roster(id)).await;
    carol.deny(SOCIAL, &people).await;
    // Alice's identically numbered bot cannot stand in for Bob's permission.
    alice.deny(SOCIAL, &change).await;
    let social = alice.get(SOCIAL).await;
    for friend in [&bob, &carol] {
        assert_eq!(contact(&social, friend)["sharing"], json!([]));
    }
    assert_eq!(
        contact(&bob.get(SOCIAL).await, &carol)["sharing"],
        json!([])
    );
    bob.post(SOCIAL, &grant(&carol, &[&guide])).await;
    let mut unconfirmed = change.clone();
    unconfirmed
        .as_object_mut()
        .expect("change")
        .remove("history");
    alice.deny(SOCIAL, &unconfirmed).await;
    for (field, value) in [
        ("history", json!(false)),
        ("grants", json!([])),
        (
            "grants",
            json!([{"bot_id":maps,"users":[carol.user,bob.user]}]),
        ),
        ("members", json!([members[0], members[2]])),
        (
            "members",
            json!([
                seat(&alice, &[&maps, &json!(999_999)]),
                members[1],
                members[2]
            ]),
        ),
    ] {
        let mut invalid = change.clone();
        invalid[field] = value;
        alice.deny(SOCIAL, &invalid).await;
    }
    expect_roster(&bob, id, &known).await;
    assert_eq!(carol.get(PEOPLE).await["rooms"], json!([]));
    carol
        .deny(PEOPLE, &send(id, None, "Uninvited", false))
        .await;
    alice.post(SOCIAL, &change).await;
    let mut stale = change;
    stale["members"][0] = seat(&alice, &[&maps, &notes]);
    assert_eq!(alice.write(SOCIAL, &stale).await.status, 409);
    expect_roster(&carol, id, &members).await;
    stale["known"] = json!([members[0], seat(&bob, &[]), members[2]]);
    assert_eq!(alice.write(SOCIAL, &stale).await.status, 409);
    let mut replacement = stale.clone();
    replacement["known"] = json!(members);
    replacement["members"][0] = seat(&alice, &[&notes]);
    alice.deny(SOCIAL, &replacement).await;
    stale["known"] = json!(members);
    alice.post(SOCIAL, &stale).await;
    let current = alice.get(SOCIAL).await;
    for friend in [&bob, &carol] {
        assert_eq!(contact(&current, friend)["sharing"], json!([]));
    }
    // The first delivery can cover both expansions. History isn't a new mention.
    assert_eq!(carol.get("/api/inbox").await["items"], json!([]));
    let view = carol.get(PEOPLE).await;
    let timeline = room(&view, id);
    assert_eq!(timeline["messages"][0]["text"], earlier);
    assert_eq!(member(timeline, &carol)["joined_after"], 1);
    bob.post(PEOPLE, &send(id, None, "@carol welcome", false))
        .await;
    let inbox = carol.get("/api/inbox").await;
    let mention = &inbox["items"][0];
    assert_eq!(mention["kind"], "mention");
    assert_eq!(
        mention["target"],
        room(&carol.get(PEOPLE).await, id)["messages"][1]["id"]
    );
    assert_eq!(mention["count"], 1);
    finish(harness).await;
}

#[tokio::test]
async fn a_room_member_can_keep_but_not_copy_or_extend_another_owners_permission() {
    let (harness, _home) = start().await;
    let (alice, bob, carol) = trio(&harness).await;
    let [guide] = bots(&alice, ["Guide"]).await;
    repeat_ids(
        &harness.db,
        &[("bot_records", guide.as_i64().expect("bot ID"))],
    )
    .await;
    let [maps] = bots(&bob, ["Maps"]).await;
    assert_eq!(guide, maps);
    let mut chat = dm(&bob);
    chat["fresh"] = json!(true);
    chat["bot_id"] = guide.clone();
    let id = &alice.post(SOCIAL, &chat).await["room"];
    let original = [seat(&alice, &[&guide]), seat(&bob, &[])];
    let plain = &bob.post(SOCIAL, &dm(&alice)).await["room"];
    let pair = [seat(&alice, &[]), seat(&bob, &[])];
    bob.deny(SOCIAL, &expand(plain, &pair, &original)).await;
    expect_roster(&alice, plain, &pair).await;

    // Adding his own bot keeps Bob's access to Guide in this room.
    let both = [seat(&alice, &[&guide]), seat(&bob, &[&maps])];
    bob.post(SOCIAL, &expand(id, &original, &both)).await;
    bob.post(PEOPLE, &send(id, Some(&alice), "Which way?", false))
        .await;
    alice
        .post(PEOPLE, &send(id, Some(&bob), "How far?", false))
        .await;

    // Carol can ask Guide in her own room with Alice. That isn't permission
    // for Bob to add her here, even though Bob can authorize Maps himself.
    chat["members"][0]["user"] = json!(carol.user);
    let other = &alice.post(SOCIAL, &chat).await["room"];
    carol
        .post(PEOPLE, &send(other, Some(&alice), "Where?", false))
        .await;
    let trio = [
        seat(&alice, &[&guide]),
        seat(&bob, &[&maps]),
        seat(&carol, &[]),
    ];
    let invite = expand(id, &both, &trio);
    bob.deny(SOCIAL, &invite).await;
    alice.deny(SOCIAL, &invite).await;
    expect_roster(&bob, id, &both).await;
    carol.deny(SOCIAL, &roster(id)).await;
    alice.post(SOCIAL, &grant(&carol, &[&guide])).await;
    bob.post(SOCIAL, &invite).await;
    expect_roster(&carol, id, &trio).await;
    carol
        .post(PEOPLE, &send(id, Some(&bob), "Show me the route", false))
        .await;
    assert_eq!(contact(&carol.get(SOCIAL).await, &bob)["bots"], json!([]));
    assert_eq!(contact(&bob.get(SOCIAL).await, &alice)["bots"], json!([]));

    alice
        .post(
            ACCOUNTS,
            &json!({"op":"suspend","user":bob.user,"suspended":true}),
        )
        .await;
    carol
        .deny(PEOPLE, &send(id, Some(&alice), "Still there?", false))
        .await;
    assert_eq!(room(&carol.get(PEOPLE).await, id)["status"], "closed");
    carol
        .post(PEOPLE, &send(other, Some(&alice), "Still here", false))
        .await;
    finish(harness).await;
}

#[tokio::test]
async fn only_the_requester_can_extend_private_ask_and_only_with_that_owners_bots() {
    let (harness, _home) = start().await;
    let (owner, bob, carol) = trio(&harness).await;
    let [maps, guide] = bots(&owner, ["Maps", "Guide"]).await;
    owner.post(SOCIAL, &grant(&bob, &[&guide])).await;
    let mut ask = dm(&owner);
    ask["direct"] = json!(true);
    ask["members"][0]["bot_id"] = guide.clone();
    let id = &bob.post(SOCIAL, &ask).await["room"];
    let first = send(id, Some(&owner), "Private trail?", false);
    bob.post(PEOPLE, &first).await;
    let known = [seat(&bob, &[]), seat(&owner, &[&guide])];
    let pair = [seat(&owner, &[&maps, &guide]), seat(&bob, &[])];
    expect_roster(&bob, id, &known).await;
    let change = expand(id, &known, &pair);
    bob.deny(SOCIAL, &change).await;
    owner.post(SOCIAL, &grant(&bob, &[&maps])).await;
    owner.post(SOCIAL, &grant(&carol, &[&maps, &guide])).await;
    for outsider in [&owner, &carol] {
        outsider.deny(SOCIAL, &roster(id)).await;
        outsider.deny(SOCIAL, &change).await;
    }
    let mut obsolete = change.clone();
    obsolete["grants"] = json!([]);
    bob.deny(SOCIAL, &obsolete).await;
    assert_eq!(bob.post(SOCIAL, &change).await, json!({"room":id}));
    expect_roster(&bob, id, &pair).await;
    let group = [
        seat(&owner, &[&maps, &guide]),
        seat(&bob, &[]),
        seat(&carol, &[]),
    ];
    bob.deny(SOCIAL, &expand(id, &pair, &group)).await;
    let [planner] = bots(&bob, ["Planner"]).await;
    bob.post(SOCIAL, &grant(&owner, &[&planner])).await;
    let delegated = [seat(&owner, &[&maps, &guide]), seat(&bob, &[&planner])];
    bob.deny(SOCIAL, &expand(id, &pair, &delegated)).await;
    owner.deny(PEOPLE, &send(id, None, "Read me", false)).await;
    bob.deny(PEOPLE, &first).await;
    let mut second = send(id, Some(&owner), "Next turn", false);
    second["target_bot"] = maps.clone();
    bob.post(PEOPLE, &second).await;
    let view = bob.get(PEOPLE).await;
    let private = room(&view, id);
    assert_eq!(private["direct"], true);
    assert_eq!(private["messages"][0]["text"], first["text"]);
    assert_eq!(private["messages"][0]["target_bot"], guide);
    assert_eq!(private["messages"][1]["target_bot"], maps);
    assert_ne!(bob.post(SOCIAL, &ask).await["room"], *id);
    for outsider in [&owner, &carol] {
        assert_eq!(outsider.get(PEOPLE).await["rooms"], json!([]));
    }
    let chat = json!({"op":"chat","fresh":true,"title":"","bot_id":planner,"members":[
        {"user":owner.user,"bot_id":null,"bot_ids":[maps,guide]},
        {"user":carol.user,"bot_id":null}]});
    let shared = &bob.post(SOCIAL, &chat).await["room"];
    assert_ne!(shared, id);
    assert_eq!(contact(&carol.get(SOCIAL).await, &bob)["bots"], json!([]));
    assert_eq!(
        room(&bob.get(PEOPLE).await, id)["messages"],
        private["messages"]
    );
    for viewer in [&owner, &bob, &carol] {
        assert_eq!(
            room(&viewer.get(PEOPLE).await, shared)["messages"],
            json!([])
        );
    }
    finish(harness).await;
}
