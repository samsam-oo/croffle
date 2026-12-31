//! Asking a friend's bot is not joining a room with that friend.

use croffle_engine::people;

use super::*;
use crate::support::invitations;

const INBOX: &str = "/api/inbox";
const NOTICES: &str = "/api/people/pending";

fn direct(owner: &Device, bot: &Value) -> Value {
    json!({"op":"chat", "direct":true, "title":"", "bot_id":null,
           "members":[{"user":owner.user,"bot_id":bot}]})
}

#[tokio::test]
async fn profile_grants_are_atomic_and_only_open_a_chat_when_the_friend_asks() {
    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let bob = owner.invite("bob").await;
    let ids = bots(
        &owner,
        [
            "Guide", "Scout", "Planner", "Mail", "Maps", "Bus", "Train", "Notes", "Weather",
        ],
    )
    .await;
    let [guide, scout, planner, mail, ..] = &ids;
    let selected = grant(&bob, &[guide, scout]);
    owner.post(SOCIAL, &request("bob")).await;
    owner.deny(SOCIAL, &selected).await;
    bob.post(SOCIAL, &action("accept", &owner)).await;
    // These IDs exist in the primary workspace, not Bob's.
    bob.deny(SOCIAL, &grant(&owner, &[guide])).await;
    let obsolete = json!({"bot_id":guide, "rules":"Dates only."});
    for invalid in [
        grant(&bob, &[]),
        grant(&bob, &[guide, guide]),
        grant(&bob, &[guide, &json!(0)]),
        grant(&bob, &[guide, &json!(999_999)]),
        grant(&bob, &ids.each_ref()),
        grant(&bob, &[&obsolete]),
        json!({"op":"share","user":bob.user,"sharing":[obsolete]}),
        json!({"op":"grant","user":bob.user,"bot_id":guide}),
    ] {
        owner.deny(SOCIAL, &invalid).await;
    }
    assert_eq!(
        contact(&owner.get(SOCIAL).await, &bob)["sharing"],
        json!([])
    );

    owner.post(SOCIAL, &grant(&bob, &[planner])).await;
    let mixed = grant(&bob, &[guide, planner]);
    assert_eq!(owner.write(SOCIAL, &mixed).await.status, 409);
    assert_eq!(
        contact(&owner.get(SOCIAL).await, &bob)["sharing"],
        json!([{"bot_id":planner}])
    );
    let ask = direct(&owner, guide);
    bob.deny(SOCIAL, &ask).await;
    assert_eq!(owner.post(SOCIAL, &selected).await, json!({}));
    let overview = owner.get(SOCIAL).await;
    let sharing = contact(&overview, &bob)["sharing"]
        .as_array()
        .expect("grants");
    assert_eq!(sharing.len(), 3);
    for bot in [planner, guide, scout] {
        assert!(sharing.contains(&json!({"bot_id":bot})));
    }
    for device in [&owner, &bob] {
        assert_eq!(device.get(PEOPLE).await["rooms"], json!([]));
    }

    bob.deny(SOCIAL, &direct(&owner, mail)).await;
    let id = &bob.post(SOCIAL, &ask).await["room"];
    let question = send(id, Some(&owner), "Where is the map?", false);
    bob.post(PEOPLE, &question).await;
    assert_eq!(room(&bob.get(PEOPLE).await, id)["direct"], true);
    assert_eq!(owner.get(PEOPLE).await["rooms"], json!([]));
    owner.post(SOCIAL, &revoke(&bob, guide)).await;
    assert_eq!(room(&bob.get(PEOPLE).await, id)["status"], "closed");
    bob.deny(PEOPLE, &question).await;
    bob.deny(SOCIAL, &ask).await;
    bob.post(SOCIAL, &direct(&owner, scout)).await;
    owner.post(SOCIAL, &grant(&bob, &[guide])).await;
    assert_ne!(bob.post(SOCIAL, &ask).await["room"], *id);
    finish(harness).await;
}

#[tokio::test]
async fn deleting_a_members_bot_ends_only_its_shares_and_rooms_and_keeps_history() {
    let (harness, _home) = start().await;
    let (alice, bob, carol) = trio(&harness).await;
    let [maps, guide] = bots(&bob, ["Maps", "Guide"]).await;
    repeat_ids(
        &harness.db,
        &[("bot_records", maps.as_i64().expect("bot ID"))],
    )
    .await;
    let [_, scout] = bots(&alice, ["Journal", "Scout"]).await;
    assert_eq!(guide, scout, "bot numbers repeat across workspaces");
    bob.post(SOCIAL, &grant(&alice, &[&maps, &guide])).await;
    alice.post(SOCIAL, &grant(&bob, &[&scout])).await;
    let ask = direct(&bob, &guide);
    let private = &alice.post(SOCIAL, &ask).await["room"];
    let question = send(private, Some(&bob), "A private question", false);
    alice.post(PEOPLE, &question).await;
    let unrelated = &bob.post(SOCIAL, &direct(&alice, &scout)).await["room"];

    // No standing grant to Carol. Guide isn't even the worker marker.
    let mut fresh = dm(&carol);
    fresh["fresh"] = json!(true);
    fresh["bot_ids"] = json!([maps, guide]);
    let shared = &bob.post(SOCIAL, &fresh).await["room"];
    let post = send(shared, None, "Keep this post", false);
    carol.post(PEOPLE, &post).await;
    let host = invitations::member(&bob.user, "Bob", Some("Guide"), true);
    let lobby = invitations::lobby("Visitors", &[host]);
    let workspace = harness.pool.workspace(&bob.user);
    invitations::hosted(&harness.pool, &workspace, &lobby, guide.as_i64()).await;
    let invitation = &lobby["id"];

    // A refused deletion must not close chats or withdraw access.
    let mut busy = harness.pool.begin().await.expect("hold Scout");
    sqlx::query("SELECT FROM croffle.bots WHERE id = $1 FOR SHARE")
        .bind(scout.as_i64().expect("Scout ID"))
        .execute(&mut *busy)
        .await
        .expect("lock Scout");
    assert_eq!(
        alice
            .write("/api/bots/delete", &json!({"bot_id":scout}))
            .await
            .status,
        409
    );
    busy.rollback().await.expect("release Scout");

    bob.post("/api/bots/delete", &json!({"bot_id":guide})).await;
    let contacts = bob.get(SOCIAL).await;
    assert_eq!(
        contact(&contacts, &alice)["sharing"],
        json!([{"bot_id":maps}])
    );
    assert_eq!(
        contact(&contacts, &alice)["bots"],
        json!([{"id":scout,"name":"Scout"}])
    );
    assert_eq!(contact(&contacts, &carol)["sharing"], json!([]));
    assert_eq!(
        contact(&alice.get(SOCIAL).await, &bob)["bots"],
        json!([{"id":maps,"name":"Maps"}])
    );

    let history = alice.get(PEOPLE).await;
    assert_eq!(room(&history, private)["status"], "closed");
    assert_eq!(
        room(&history, private)["messages"][0]["text"],
        question["text"]
    );
    let owner = bob.get(PEOPLE).await;
    assert!(!owner.to_string().contains("A private question"));
    assert_eq!(room(&owner, unrelated)["status"], "active");
    assert_eq!(room(&owner, invitation)["status"], "closed");
    for viewer in [&bob, &carol] {
        let view = viewer.get(PEOPLE).await;
        let timeline = room(&view, shared);
        assert_eq!(timeline["status"], "closed");
        assert_eq!(timeline["messages"][0]["text"], post["text"]);
    }
    alice.deny(PEOPLE, &question).await;
    alice.deny(SOCIAL, &ask).await;
    carol.deny(PEOPLE, &post).await;
    bob.deny(SOCIAL, &fresh).await;
    bob.deny(SOCIAL, &grant(&alice, &[&guide])).await;
    bob.deny(PEOPLE, &lobby).await;
    alice.post(SOCIAL, &direct(&bob, &maps)).await;
    bob.post(PEOPLE, &send(unrelated, Some(&alice), "Still here?", false))
        .await;
    finish(harness).await;
}

#[tokio::test]
async fn room_order_is_private_and_excludes_bot_owner_and_closed_replicas() {
    const TREE: &str = "/api/chat/tree";
    let (harness, _home) = start().await;
    let (alice, bob, carol) = trio(&harness).await;
    let [guide] = bots(&alice, ["Guide"]).await;
    alice.post(SOCIAL, &grant(&bob, &[&guide])).await;
    let hidden = &bob.post(SOCIAL, &direct(&alice, &guide)).await["room"];
    let group = json!({"op":"chat","fresh":true,"title":"Trip","bot_id":null,
        "members":[{"user":bob.user,"bot_id":null},{"user":carol.user,"bot_id":null}]});
    let shared = &alice.post(SOCIAL, &group).await["room"];
    bob.post(PEOPLE, &send(shared, None, "See you", false))
        .await;
    let history = alice.get(PEOPLE).await;
    let peer = bob.get(PEOPLE).await;
    let peer_tree = bob.get(TREE).await;
    let folder = &alice
        .post(TREE, &json!({"op":"folder","title":"Mine"}))
        .await["id"];
    let tree = alice.get(TREE).await;
    let id = &tree["rooms"][0]["id"];
    assert_eq!(tree["rooms"], json!([{"id":id,"room_id":shared}]));
    let private: i64 =
        sqlx::query_scalar("SELECT roster_id FROM croffle.people_rooms WHERE id = $1")
            .bind(hidden.as_str().expect("private room ID"))
            .fetch_one(&harness.pool)
            .await
            .expect("answering replica");
    let move_room = |room: &Value| json!({"op":"reorder","kind":"room","id":room,"target_kind":"folder","target_id":folder,"after":false});
    let move_folder = |room: &Value| json!({"op":"reorder","kind":"folder","id":folder,"target_kind":"room","target_id":room,"after":true});
    let file_room = |room: &Value| json!({"op":"move","kind":"room","id":room,"folder_id":folder});
    let worker = json!(private);
    for body in [move_room(&worker), move_folder(&worker), file_room(&worker)] {
        assert_eq!(alice.write(TREE, &body).await.status, 400);
    }
    assert_eq!(alice.post(TREE, &move_room(id)).await, json!({"id":id}));
    assert_eq!(
        alice.get(TREE).await["order"][0],
        json!({"kind":"room","id":id})
    );
    assert_eq!(alice.post(TREE, &file_room(id)).await, json!({"id":id}));
    let filed = json!([{"id":id,"room_id":shared,"folder_id":folder}]);
    assert_eq!(alice.get(TREE).await["rooms"], filed);

    // Bob has his own local copy of the same room, but no such folder.
    let peer_room = peer_tree["rooms"]
        .as_array()
        .expect("Bob's rooms")
        .iter()
        .find(|item| item["room_id"] == *shared)
        .expect("Bob's copy");
    assert_eq!(
        bob.write(TREE, &file_room(&peer_room["id"])).await.status,
        400
    );
    assert_eq!(bob.get(TREE).await, peer_tree);
    assert_eq!(
        room(&alice.get(PEOPLE).await, shared),
        room(&history, shared)
    );
    assert_eq!(room(&bob.get(PEOPLE).await, shared), room(&peer, shared));

    // A new post updates the shared timeline, not Alice's local placement.
    carol
        .post(PEOPLE, &send(shared, None, "At noon", false))
        .await;
    assert_eq!(alice.get(TREE).await["rooms"], filed);

    alice
        .post(PEOPLE, &json!({"op":"close","room":shared}))
        .await;
    assert_eq!(room(&alice.get(PEOPLE).await, shared)["status"], "closed");
    let closed = alice.get(TREE).await;
    assert!(closed.get("rooms").is_none());
    assert!(
        closed["order"]
            .as_array()
            .expect("order")
            .iter()
            .all(|item| item["kind"] != "room")
    );
    for body in [move_room(id), move_folder(id), file_room(id)] {
        assert_eq!(alice.write(TREE, &body).await.status, 400);
    }
    assert_eq!(alice.get(TREE).await, closed);
    finish(harness).await;
}

#[tokio::test]
async fn only_a_shared_bot_can_join_and_the_same_roster_stays_separate() {
    let (harness, _home) = start().await;
    let (owner, bob, carol) = trio(&harness).await;
    let [guide, scout] = bots(&owner, ["Guide", "Scout"]).await;
    let [mine] = bots(&bob, ["Planner"]).await;
    let ask = direct(&owner, &guide);
    owner.post(SOCIAL, &grant(&carol, &[&guide])).await;
    bob.deny(SOCIAL, &ask).await;
    owner.post(SOCIAL, &grant(&bob, &[&guide, &scout])).await;

    // Each of these could otherwise create a valid shared chat or widen access.
    for (field, value) in [
        ("direct", json!(false)),
        ("direct", Value::Null),
        ("title", json!("Trip")),
        ("members", json!([{"user":owner.user,"bot_id":null}])),
        (
            "members",
            json!([{"user":owner.user,"bot_id":null,"bot_ids":[guide]}]),
        ),
        (
            "members",
            json!([{"user":owner.user,"bot_id":guide,"bot_ids":[guide,scout]}]),
        ),
        (
            "members",
            json!([ask["members"][0],{"user":carol.user,"bot_id":null}]),
        ),
    ] {
        let mut invalid = ask.clone();
        invalid[field] = value;
        bob.deny(SOCIAL, &invalid).await;
    }
    let mut delegate = ask.clone();
    delegate["bot_id"] = mine.clone();
    bob.deny(SOCIAL, &delegate).await;
    assert_eq!(
        contact(&bob.get(SOCIAL).await, &owner)["sharing"],
        json!([])
    );
    bob.post(SOCIAL, &grant(&owner, &[&mine])).await;
    bob.deny(SOCIAL, &delegate).await;
    delegate["bot_id"] = Value::Null;
    delegate["bot_ids"] = json!([mine]);
    bob.deny(SOCIAL, &delegate).await;

    let mut public = dm(&bob);
    public["bot_id"] = guide.clone();
    let group = &owner.post(SOCIAL, &public).await["room"];
    owner
        .post(PEOPLE, &send(group, None, "Welcome", false))
        .await;
    let opened = bob.post(SOCIAL, &ask).await;
    let id = &opened["room"];
    assert_ne!(id, group);
    assert_eq!(bob.post(SOCIAL, &ask).await, opened);
    assert_ne!(bob.post(SOCIAL, &direct(&owner, &scout)).await, opened);
    assert_ne!(carol.post(SOCIAL, &ask).await, opened);
    assert_eq!(owner.post(SOCIAL, &public).await["room"], *group);
    let mine = bob.get(PEOPLE).await;
    assert_eq!(room(&mine, id)["direct"], true);
    assert_eq!(room(&mine, id)["messages"], json!([]));
    assert!(room(&mine, group).get("direct").is_none());
    assert_eq!(room(&mine, group)["messages"][0]["text"], "Welcome");

    // Even knowing the room ID must not grant a human posting seat to the owner.
    let close = json!({"op":"close", "room":id});
    owner.deny(PEOPLE, &close).await;
    for sender in [&owner, &bob, &carol] {
        sender
            .deny(PEOPLE, &send(id, None, "Human post", false))
            .await;
        sender
            .deny(PEOPLE, &send(id, Some(&owner), "Delegate", true))
            .await;
    }
    let question = send(id, Some(&owner), "Private question", false);
    owner.deny(PEOPLE, &question).await;
    carol.deny(PEOPLE, &question).await;
    bob.post(PEOPLE, &question).await;
    let visible = owner.get(PEOPLE).await;
    assert_eq!(visible["rooms"].as_array().expect("rooms").len(), 1);
    assert_eq!(room(&visible, group)["messages"][0]["text"], "Welcome");
    bob.post(PEOPLE, &close).await;
    bob.deny(PEOPLE, &question).await;
    assert_eq!(room(&bob.get(PEOPLE).await, id)["status"], "closed");
    assert_ne!(bob.post(SOCIAL, &ask).await, opened);
    finish(harness).await;
}

fn direct_set(owner: &Device, bots: &[&Value]) -> Value {
    json!({"op":"chat", "direct":true, "title":"", "bot_id":null,
           "members":[{"user":owner.user,"bot_id":null,"bot_ids":bots}]})
}

#[tokio::test]
async fn private_rooms_reuse_only_the_same_granted_set_and_requester() {
    let (harness, _home) = start().await;
    let (owner, bob, carol) = trio(&harness).await;
    let ids = bots(
        &owner,
        [
            "Scout", "Guide", "Maps", "Mail", "Bus", "Train", "Notes", "Plans", "Weather",
        ],
    )
    .await;
    let [scout, guide, maps, ..] = &ids;
    let pair = direct_set(&owner, &[scout, guide]);
    owner.post(SOCIAL, &grant(&carol, &[scout, guide])).await;
    owner.post(SOCIAL, &grant(&bob, &[scout])).await;
    bob.deny(SOCIAL, &pair).await;
    assert_eq!(bob.get(PEOPLE).await["rooms"], json!([]));
    owner.post(SOCIAL, &grant(&bob, &ids.each_ref()[1..])).await;
    bob.deny(SOCIAL, &direct_set(&owner, &[scout, scout])).await;
    bob.deny(SOCIAL, &direct_set(&owner, &ids.each_ref())).await;
    bob.post(SOCIAL, &direct_set(&owner, &ids.each_ref()[..8]))
        .await;

    let mut public = dm(&bob);
    public["bot_ids"] = json!([guide, scout]);
    let group = &owner.post(SOCIAL, &public).await["room"];
    owner
        .post(PEOPLE, &send(group, None, "Welcome", false))
        .await;
    let before = owner_view(&owner).await;
    let opened = bob.post(SOCIAL, &pair).await;
    let id = &opened["room"];
    assert_ne!(id, group);
    assert_eq!(
        bob.post(SOCIAL, &direct_set(&owner, &[guide, scout])).await,
        opened
    );
    assert_ne!(bob.post(SOCIAL, &direct(&owner, scout)).await, opened);
    let other = direct_set(&owner, &[scout, maps]);
    let unaffected = bob.post(SOCIAL, &other).await;
    assert_ne!(unaffected, opened);
    let carols = carol.post(SOCIAL, &pair).await;
    assert_ne!(carols, opened);
    let mut ask = send(id, Some(&owner), "Private route?", false);
    ask["target_bot"] = scout.clone();
    bob.post(PEOPLE, &ask).await;
    assert_eq!(owner_view(&owner).await, before);
    let view = bob.get(PEOPLE).await;
    assert_eq!(room(&view, id)["direct"], true);
    assert_eq!(room(&view, group)["messages"][0]["text"], "Welcome");
    assert_eq!(room(&view, &unaffected["room"])["messages"], json!([]));

    // Losing even the unaddressed second bot ends this room, not the others.
    owner.post(SOCIAL, &revoke(&bob, guide)).await;
    bob.deny(SOCIAL, &pair).await;
    bob.deny(PEOPLE, &ask).await;
    assert_eq!(bob.post(SOCIAL, &other).await, unaffected);
    assert_eq!(carol.post(SOCIAL, &pair).await, carols);
    owner.post(SOCIAL, &grant(&bob, &[guide])).await;
    assert_ne!(bob.post(SOCIAL, &pair).await, opened);
    let after = bob.get(PEOPLE).await;
    assert_eq!(room(&after, id)["status"], "closed");
    assert_eq!(room(&after, id)["messages"], room(&view, id)["messages"]);
    finish(harness).await;
}

// Even an unchanged empty list could leak activity via the polling validators.
async fn owner_view(owner: &Device) -> (Value, Value, [String; 2]) {
    let overview = owner.read(PEOPLE).await;
    let inbox = owner.read(INBOX).await;
    let tags = [&overview, &inbox].map(|r| r.header("etag").expect("validator").to_owned());
    (parsed(overview, 200), parsed(inbox, 200), tags)
}

async fn hidden(owner: &Device) -> [String; 2] {
    let (overview, inbox, tags) = owner_view(owner).await;
    assert_eq!(overview["rooms"], json!([]));
    assert_eq!(overview["pending"], json!([]));
    assert_eq!(inbox["items"], json!([]));
    assert_eq!(owner.get(NOTICES).await["pending"], json!([]));
    tags
}

fn member_bots<'a>(view: &'a Value, id: &Value, owner: &Device) -> &'a Value {
    &member(room(view, id), owner)["bots"]
}

#[tokio::test]
async fn private_batch_needs_a_separate_confirmation_and_decision_for_each_bot() {
    let (harness, fakes, state) = answers::with_worker().await;
    let owner = Device::owner(&harness).await;
    let bob = owner.invite("bob").await;
    friends(&owner, &bob, "bob").await;
    let [scout, guide, maps] = bots(&owner, ["Scout", "Guide", "Maps"]).await;
    configure(
        &owner,
        &[&scout, &guide],
        &harness.pool,
        &fakes,
        "",
        TOKEN_A,
    )
    .await;
    owner
        .post(SOCIAL, &grant(&bob, &[&scout, &guide, &maps]))
        .await;
    let before = hidden(&owner).await;
    let id = &bob
        .post(SOCIAL, &direct_set(&owner, &[&scout, &guide]))
        .await["room"];
    let private = "Where is the red map?";
    let answer = "In the blue bag.";
    let mut one = send(id, Some(&owner), private, false);
    bob.deny(PEOPLE, &one).await;
    bob.deny(PEOPLE, &send(id, None, private, false)).await;
    one["target_bot"] = maps.clone();
    bob.deny(PEOPLE, &one).await;
    one["target_bot"] = scout.clone();
    one["via_bot"] = json!(true);
    bob.deny(PEOPLE, &one).await;
    one["via_bot"] = json!(false);
    one["target_bot"] = guide.clone();
    owner.deny(PEOPLE, &one).await;
    bob.post(PEOPLE, &one).await;
    fakes.review(&json!({"kind":"reply", "text":answer}).to_string());
    people::tick(&state).await.expect("answer as Guide");

    let answered = bob.get(PEOPLE).await;
    let quoted = &room(&answered, id)["messages"][1]["id"];
    let question = "When does the train leave?";
    let mut all = quoting(id, question, quoted);
    all["targets"] = json!([{"user":owner.user,"bot_id":scout},{"user":owner.user,"bot_id":guide}]);
    let mut invalid = all.clone();
    invalid["targets"][1]["bot_id"] = maps;
    bob.deny(PEOPLE, &invalid).await;
    owner.deny(PEOPLE, &all).await;
    all["via_bot"] = json!(true);
    bob.deny(PEOPLE, &all).await;
    all["via_bot"] = json!(false);
    bob.post(PEOPLE, &all).await;
    fakes.review(&json!({"kind":"offer","language":"en","draft":private}).to_string());
    for _ in 0..2 {
        people::tick(&state).await.expect("offer");
    }
    assert_eq!(hidden(&owner).await, before);
    let view = bob.get(PEOPLE).await;
    assert_eq!(
        member_bots(&view, id, &owner),
        &json!([
            {"id":scout, "name":"Scout", "allow_bots":false},
            {"id":guide, "name":"Guide", "allow_bots":false}
        ])
    );
    let [asked, reply, a, b, x, y] = room(&view, id)["messages"]
        .as_array()
        .expect("log")
        .as_slice()
    else {
        panic!("one explicit exchange and two independent offers")
    };
    assert_eq!(asked["target_bot"], guide);
    assert_eq!(reply["author_bot"], guide);
    assert_eq!(reply["text"], answer);
    assert!(a["batch"].is_string());
    assert_eq!(a["batch"], b["batch"]);
    let [first, second] = [a, b].map(|q| q["id"].as_str().expect("question ID"));
    assert_eq!(
        copy(&view, id)["quotes"],
        json!({(first):quoted, (second):quoted})
    );
    let confirm = |bot: &Value| {
        let q = [a, b]
            .into_iter()
            .find(|q| q["target_bot"] == *bot)
            .expect("question");
        assert_eq!(q["text"], question);
        let offer = [x, y]
            .into_iter()
            .find(|o| o["reply_to"] == q["id"])
            .expect("offer");
        assert_eq!(offer["kind"], "offer");
        assert_eq!(offer["author_bot"], *bot);
        json!({"op":"confirm","room":id,"offer":offer["id"]})
    };
    let guide_confirm = confirm(&guide);
    owner.deny(PEOPLE, &guide_confirm).await;
    bob.post(PEOPLE, &guide_confirm).await;
    people::tick(&state).await.expect("Guide review only");
    let (review, feed, _) = owner_view(&owner).await;
    let confirmed = bob.get(PEOPLE).await;
    let guide_request = &room(&confirmed, id)["messages"][6]["id"];
    assert_eq!(
        review["pending"],
        json!([{"room":id,"request":guide_request,"question":question,
        "requester":bob.user,"via_bot":false,"target_bot":guide,"draft":""}])
    );
    assert_eq!(
        owner.get(NOTICES).await["pending"],
        json!([{"room":id,"bot_id":guide}])
    );
    assert_eq!(room(&review, id)["messages"], json!([]));
    assert_eq!(review["rooms"][0]["sent_at"], json!([]));
    assert_eq!(review["rooms"][0]["quotes"], json!({}));
    assert_eq!(review["rooms"][0]["replies"], false);
    assert_eq!(review["rooms"][0]["bot_id"], guide);
    assert!(review["rooms"][0].get("rules").is_none());
    assert!(review["rooms"][0].get("bot_rules").is_none());
    assert_eq!(
        member_bots(&review, id, &owner),
        &json!([{"id":guide,"name":"Guide","allow_bots":false}])
    );
    assert_eq!(feed["items"][0]["target"], *guide_request);
    for visible in [review.to_string(), feed.to_string()] {
        for secret in ["Scout", private, answer] {
            assert!(!visible.contains(secret));
        }
    }
    let prompts = fakes.lines("review-codex-alpha");
    let [explicit, first, second] = prompts.as_slice() else {
        panic!("one run per question")
    };
    assert!(explicit.contains("Guide") && explicit.contains(private));
    // Asking both bots must not give Scout the earlier exchange with Guide.
    assert_ne!(first.contains("Scout"), second.contains("Scout"));
    for prompt in [first, second] {
        assert!(prompt.contains(question));
        let is_guide = prompt.contains("Guide");
        assert_ne!(is_guide, prompt.contains("Scout"));
        assert_eq!(prompt.contains(private), is_guide);
        assert_eq!(prompt.contains(answer), is_guide);
        // Not even by quoting Guide's answer to both.
        let lines = answers::disclosed(prompt);
        let place = |kind: &str| lines.iter().position(|line| line.get(kind).is_some());
        let quote = place("quoted");
        assert_eq!(quote.is_some(), is_guide);
        if let Some(at) = quote {
            assert_eq!(lines[at]["quoted"]["id"], *quoted);
            assert_eq!(lines[at]["quoted"]["text"], answer);
            assert!(at < place("earlier").expect("earlier exchange"));
        }
    }

    bob.post(PEOPLE, &confirm(&scout)).await;
    people::tick(&state).await.expect("both reviews");
    let both = owner.get(PEOPLE).await;
    assert_eq!(both["pending"].as_array().expect("two requests").len(), 2);
    let confirmed = bob.get(PEOPLE).await;
    let scout_request = &room(&confirmed, id)["messages"][7]["id"];
    let decide = |request: &Value, text: &str| {
        json!({"op":"resolve","room":id,"request":request,
        "action":"once","text":text})
    };
    let approve = decide(guide_request, "Friday.");
    bob.deny(PEOPLE, &approve).await;
    owner.post(PEOPLE, &approve).await;
    owner.deny(PEOPLE, &approve).await;
    let left = owner.get(PEOPLE).await;
    assert_eq!(
        left["pending"],
        json!([{"room":id,"request":scout_request,"question":question,
        "requester":bob.user,"via_bot":false,"target_bot":scout,"draft":""}])
    );
    assert_eq!(
        member_bots(&left, id, &owner),
        &json!([{"id":scout,"name":"Scout","allow_bots":false}])
    );
    owner.post(PEOPLE, &decide(scout_request, "At noon.")).await;
    hidden(&owner).await;
    let after = bob.get(PEOPLE).await;
    let log = &room(&after, id)["messages"];
    for (decision, bot, request, text) in [
        (&log[8], &guide, guide_request, "Friday."),
        (&log[9], &scout, scout_request, "At noon."),
    ] {
        assert_eq!(decision["author_bot"], *bot);
        assert_eq!(decision["reply_to"], *request);
        assert_eq!(decision["text"], text);
    }
    drop(state);
    finish(harness).await;
}

#[tokio::test]
async fn only_the_confirmed_question_reaches_the_owner_until_resolved() {
    let (harness, fakes, state) = answers::with_worker().await;
    let owner = Device::owner(&harness).await;
    let bob = owner.invite("bob").await;
    friends(&owner, &bob, "bob").await;
    let [guide] = bots(&owner, ["Guide"]).await;
    configure(&owner, &[&guide], &harness.pool, &fakes, "", TOKEN_A).await;
    owner.post(SOCIAL, &grant(&bob, &[&guide])).await;
    // Existing grants retain their historical text, but it is not bot context.
    let rule = "Give dates, not venues.";
    sqlx::query("UPDATE croffle.bot_shares SET rules = $1 WHERE friend_id = $2")
        .bind(rule)
        .bind(&bob.user)
        .execute(&harness.pool)
        .await
        .expect("legacy grant");
    assert_eq!(
        contact(&owner.get(SOCIAL).await, &bob)["sharing"],
        json!([{"bot_id":guide}])
    );
    let baseline = hidden(&owner).await;
    let ai = owner.get("/api/ai").await;
    let ask = direct(&owner, &guide);
    let id = &bob.post(SOCIAL, &ask).await["room"];
    let private = "@owner Is the red map ready?";
    let answer = "The map is in the blue bag.";
    bob.post(PEOPLE, &send(id, Some(&owner), private, false))
        .await;
    assert_eq!(hidden(&owner).await, baseline);
    fakes.review(&json!({"kind":"reply","text":answer}).to_string());
    people::tick(&state).await.expect("answer as Guide");
    let view = bob.get(PEOPLE).await;
    assert_eq!(view["rooms"][0]["me"], bob.user);
    assert_eq!(view["rooms"][0]["bot_id"], Value::Null);
    let log = &room(&view, id)["messages"];
    assert_eq!(log[0]["text"], private);
    assert_eq!(log[1]["reply_to"], log[0]["id"]);
    assert_eq!(log[1]["author"], owner.user);
    assert_eq!(log[1]["via_bot"], true);
    assert_eq!(log[1]["text"], answer);
    assert_eq!(bob.get(INBOX).await["items"][0]["body"], answer);
    assert_eq!(hidden(&owner).await, baseline);

    // A model with the conversation in context can quote it in its draft.
    let question = "When is the workshop?";
    bob.post(PEOPLE, &send(id, Some(&owner), question, false))
        .await;
    fakes.review(&json!({"kind":"offer","language":"en","draft":private}).to_string());
    people::tick(&state).await.expect("offer");
    let view = bob.get(PEOPLE).await;
    let offer = &room(&view, id)["messages"][3];
    assert_eq!(offer["kind"], "offer");
    assert_eq!(hidden(&owner).await, baseline);
    assert_eq!(owner.get("/api/ai").await["accounts"], ai["accounts"]);
    let confirm = json!({"op":"confirm","room":id,"offer":offer["id"]});
    owner.deny(PEOPLE, &confirm).await;
    bob.post(PEOPLE, &confirm).await;
    people::tick(&state).await.expect("open review");
    let view = bob.get(PEOPLE).await;
    let request = &room(&view, id)["messages"][4]["id"];
    let (review, feed, tags) = owner_view(&owner).await;
    assert_eq!(review["rooms"][0]["bot_id"], guide);
    assert_eq!(room(&review, id)["direct"], true);
    assert_eq!(room(&review, id)["messages"], json!([]));
    assert_eq!(
        review["pending"],
        json!([{"room":id,"request":request,"question":question,
        "requester":bob.user,"via_bot":false,"draft":""}])
    );
    assert_eq!(
        owner.get(NOTICES).await["pending"],
        json!([{"room":id,"bot_id":guide}])
    );
    let [item] = feed["items"].as_array().expect("items").as_slice() else {
        panic!("only the consent request")
    };
    assert_eq!(item["kind"], "request");
    assert_eq!(item["pending"], true);
    assert_eq!(item["room"], *id);
    assert_eq!(item["target"], *request);
    for visible in [review.to_string(), feed.to_string()] {
        assert!(!visible.contains(private) && !visible.contains(answer));
    }

    // A pending request authorizes neither other messages nor arbitrary posts.
    owner
        .deny(PEOPLE, &send(id, None, "Unsolicited", false))
        .await;
    let unrelated = "@owner Don't share the guest list.";
    bob.post(PEOPLE, &send(id, Some(&owner), unrelated, false))
        .await;
    assert_eq!(owner_view(&owner).await, (review, feed, tags));
    let preview = json!({"op":"preview","room":id,"request":request,"text":"Mention Friday."});
    owner.deny(PEOPLE, &preview).await;
    let prompts = fakes.lines("review-codex-alpha");
    let [first, follow_up] = prompts.as_slice() else {
        panic!("only the two private turns")
    };
    assert!(follow_up.contains(private) && follow_up.contains(answer));
    assert!(follow_up.contains(question) && !follow_up.contains(unrelated));
    assert!(!first.contains(rule) && !follow_up.contains(rule));
    let approved = "Friday morning.";
    let resolve = json!({"op":"resolve","room":id,"request":request,
                         "action":"once","text":approved});
    bob.deny(PEOPLE, &resolve).await;
    owner.post(PEOPLE, &resolve).await;
    owner.deny(PEOPLE, &resolve).await;
    hidden(&owner).await;
    let after = bob.get(PEOPLE).await;
    let decision = room(&after, id)["messages"]
        .as_array()
        .expect("log")
        .last()
        .expect("decision");
    assert_eq!(decision["reply_to"], *request);
    assert_eq!(decision["text"], approved);
    assert!(!after.to_string().contains(rule));

    // Revoking before the next worker pass also cancels the unrelated question.
    owner.post(SOCIAL, &revoke(&bob, &guide)).await;
    people::tick(&state).await.expect("revocation");
    assert_eq!(fakes.lines("review-codex-alpha"), prompts);
    bob.deny(SOCIAL, &ask).await;
    bob.deny(PEOPLE, &send(id, Some(&owner), "Still there?", false))
        .await;
    let history = bob.get(PEOPLE).await;
    assert_eq!(room(&history, id)["status"], "closed");
    assert_eq!(room(&history, id)["messages"], room(&after, id)["messages"]);
    hidden(&owner).await;
    drop(state);
    finish(harness).await;
}
