//! Asking a friend's bot is not joining a room with that friend.

use croffle_engine::people;

use super::*;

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
    let give = |bots: &[&Value]| json!({"op":"grant", "user":bob.user, "bot_ids":bots});
    let selected = give(&[guide, scout]);
    owner.post(SOCIAL, &request("bob")).await;
    owner.deny(SOCIAL, &selected).await;
    bob.post(SOCIAL, &action("accept", &owner)).await;
    // These IDs exist in the primary workspace, not Bob's.
    bob.deny(
        SOCIAL,
        &json!({"op":"grant","user":owner.user,"bot_ids":[guide]}),
    )
    .await;
    for invalid in [
        give(&[]),
        give(&[guide, guide]),
        give(&[guide, &json!(0)]),
        give(&[guide, &json!(999_999)]),
        json!({"op":"grant","user":bob.user,"bot_ids":ids}),
        json!({"op":"grant","user":bob.user,"bot_id":guide}),
    ] {
        owner.deny(SOCIAL, &invalid).await;
    }
    assert_eq!(
        contact(&owner.get(SOCIAL).await, &bob)["sharing"],
        json!([])
    );

    let existing = grant(planner, true, "Dates only.");
    owner.post(SOCIAL, &share(&bob, &[&existing])).await;
    let mixed = give(&[guide, planner]);
    assert_eq!(owner.write(SOCIAL, &mixed).await.status, 409);
    assert_eq!(
        contact(&owner.get(SOCIAL).await, &bob)["sharing"],
        json!([existing])
    );
    let ask = direct(&owner, guide);
    bob.deny(SOCIAL, &ask).await;
    assert_eq!(owner.post(SOCIAL, &selected).await, json!({}));
    let scout_access = grant(scout, false, "");
    let overview = owner.get(SOCIAL).await;
    let sharing = contact(&overview, &bob)["sharing"]
        .as_array()
        .expect("grants");
    assert_eq!(sharing.len(), 3);
    assert!(sharing.contains(&existing));
    assert!(sharing.contains(&grant(guide, false, "")));
    assert!(sharing.contains(&scout_access));
    for device in [&owner, &bob] {
        assert_eq!(device.get(PEOPLE).await["rooms"], json!([]));
    }

    bob.deny(SOCIAL, &direct(&owner, mail)).await;
    let id = &bob.post(SOCIAL, &ask).await["room"];
    let question = send(id, Some(&owner), "Where is the map?", false);
    bob.post(PEOPLE, &question).await;
    assert_eq!(room(&bob.get(PEOPLE).await, id)["direct"], true);
    assert_eq!(owner.get(PEOPLE).await["rooms"], json!([]));
    owner
        .post(SOCIAL, &share(&bob, &[&scout_access, &existing]))
        .await;
    assert_eq!(room(&bob.get(PEOPLE).await, id)["status"], "closed");
    bob.deny(PEOPLE, &question).await;
    bob.deny(SOCIAL, &ask).await;
    bob.post(SOCIAL, &direct(&owner, scout)).await;
    owner.post(SOCIAL, &give(&[guide])).await;
    assert_ne!(bob.post(SOCIAL, &ask).await["room"], *id);
    finish(harness).await;
}

#[tokio::test]
async fn room_order_is_private_and_excludes_bot_owner_and_closed_replicas() {
    const TREE: &str = "/api/chat/tree";
    let (harness, _home) = start().await;
    let alice = Device::owner(&harness).await;
    let bob = alice.invite("bob").await;
    friends(&alice, &bob, "bob").await;
    let [guide] = bots(&alice, ["Guide"]).await;
    alice
        .post(SOCIAL, &share(&bob, &[&grant(&guide, false, "")]))
        .await;
    let hidden = &bob.post(SOCIAL, &direct(&alice, &guide)).await["room"];
    let shared = &alice.post(SOCIAL, &dm(&bob)).await["room"];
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
    for body in [move_room(&json!(private)), move_folder(&json!(private))] {
        assert_eq!(alice.write(TREE, &body).await.status, 400);
    }
    assert_eq!(alice.post(TREE, &move_room(id)).await, json!({"id":id}));
    assert_eq!(
        alice.get(TREE).await["order"][0],
        json!({"kind":"room","id":id})
    );
    assert_eq!(bob.get(TREE).await, peer_tree);
    assert_eq!(
        room(&alice.get(PEOPLE).await, shared),
        room(&history, shared)
    );
    assert_eq!(room(&bob.get(PEOPLE).await, shared), room(&peer, shared));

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
    for body in [move_room(id), move_folder(id)] {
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
    let access = grant(&guide, true, "");
    owner.post(SOCIAL, &share(&carol, &[&access])).await;
    bob.deny(SOCIAL, &ask).await;
    owner
        .post(SOCIAL, &share(&bob, &[&access, &grant(&scout, false, "")]))
        .await;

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
    bob.post(SOCIAL, &share(&owner, &[&grant(&mine, false, "")]))
        .await;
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
    let grants = ids.each_ref().map(|id| grant(id, false, ""));
    let pair = direct_set(&owner, &[scout, guide]);
    owner
        .post(SOCIAL, &share(&carol, &grants.each_ref()[..2]))
        .await;
    owner.post(SOCIAL, &share(&bob, &[&grants[0]])).await;
    bob.deny(SOCIAL, &pair).await;
    assert_eq!(bob.get(PEOPLE).await["rooms"], json!([]));
    owner.post(SOCIAL, &share(&bob, &grants.each_ref())).await;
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
    owner
        .post(SOCIAL, &share(&bob, &[&grants[0], &grants[2]]))
        .await;
    bob.deny(SOCIAL, &pair).await;
    bob.deny(PEOPLE, &ask).await;
    assert_eq!(bob.post(SOCIAL, &other).await, unaffected);
    assert_eq!(carol.post(SOCIAL, &pair).await, carols);
    owner
        .post(SOCIAL, &share(&bob, &grants.each_ref()[..3]))
        .await;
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
    let scout_rule = "Do not disclose prices.";
    let guide_rule = "Give dates only.";
    owner
        .post(
            SOCIAL,
            &share(
                &bob,
                &[
                    &grant(&scout, true, scout_rule),
                    &grant(&guide, false, guide_rule),
                    &grant(&maps, false, ""),
                ],
            ),
        )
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

    let question = "When does the train leave?";
    let mut all = send(id, None, question, false);
    all["targets"] = json!([{"user":owner.user,"bot_id":scout},{"user":owner.user,"bot_id":guide}]);
    let mut invalid = all.clone();
    invalid["targets"][1]["bot_id"] = maps;
    bob.deny(PEOPLE, &invalid).await;
    owner.deny(PEOPLE, &all).await;
    all["via_bot"] = json!(true);
    bob.deny(PEOPLE, &all).await;
    all["via_bot"] = json!(false);
    bob.post(PEOPLE, &all).await;
    fakes
        .review(&json!({"kind":"offer","language":"en","draft":private,"rule":answer}).to_string());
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
        "requester":bob.user,"via_bot":false,"target_bot":guide,"draft":"","rule":""}])
    );
    assert_eq!(
        owner.get(NOTICES).await["pending"],
        json!([{"room":id,"bot_id":guide}])
    );
    assert_eq!(room(&review, id)["messages"], json!([]));
    assert_eq!(review["rooms"][0]["bot_id"], guide);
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
    let preview =
        json!({"op":"preview","room":id,"request":guide_request,"text":"Mention Friday."});
    fakes.review(&json!({"text":"Friday."}).to_string());
    assert_eq!(owner.post(PEOPLE, &preview).await["text"], "Friday.");
    let prompts = fakes.lines("review-codex-alpha");
    let [explicit, first, second, preview] = prompts.as_slice() else {
        panic!("one run per question, then the confirmed preview")
    };
    for prompt in [explicit, preview] {
        assert!(prompt.contains(guide_rule) && !prompt.contains(scout_rule));
    }
    assert!(preview.contains(question) && !preview.contains(private) && !preview.contains(answer));
    assert_ne!(first.contains(scout_rule), second.contains(scout_rule));
    for prompt in [first, second] {
        assert_ne!(prompt.contains(guide_rule), prompt.contains(scout_rule));
    }

    bob.post(PEOPLE, &confirm(&scout)).await;
    people::tick(&state).await.expect("both reviews");
    let both = owner.get(PEOPLE).await;
    assert_eq!(both["pending"].as_array().expect("two requests").len(), 2);
    let confirmed = bob.get(PEOPLE).await;
    let scout_request = &room(&confirmed, id)["messages"][7]["id"];
    let decide = |request: &Value, text: &str| {
        json!({"op":"resolve","room":id,"request":request,
        "action":"once","text":text,"rule":""})
    };
    let approve = decide(guide_request, "Friday.");
    bob.deny(PEOPLE, &approve).await;
    owner.post(PEOPLE, &approve).await;
    owner.deny(PEOPLE, &approve).await;
    let left = owner.get(PEOPLE).await;
    assert_eq!(
        left["pending"],
        json!([{"room":id,"request":scout_request,"question":question,
        "requester":bob.user,"via_bot":false,"target_bot":scout,"draft":"","rule":""}])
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
    let rule = "Give dates, not venues.";
    owner
        .post(SOCIAL, &share(&bob, &[&grant(&guide, false, rule)]))
        .await;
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

    // A model with the conversation in context can quote it in either suggestion.
    let question = "When is the workshop?";
    bob.post(PEOPLE, &send(id, Some(&owner), question, false))
        .await;
    fakes
        .review(&json!({"kind":"offer","language":"en","draft":private,"rule":answer}).to_string());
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
        "requester":bob.user,"via_bot":false,"draft":"","rule":""}])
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
    let approved = "Friday morning.";
    fakes.review(&json!({"text":approved}).to_string());
    assert_eq!(owner.post(PEOPLE, &preview).await["text"], approved);
    let prompts = fakes.lines("review-codex-alpha");
    let [_, follow_up, prompt] = prompts.as_slice() else {
        panic!("two private turns and one owner preview")
    };
    assert!(follow_up.contains(private) && follow_up.contains(answer));
    assert!(prompt.contains(question) && prompt.contains(rule));
    for hidden in [private, answer, unrelated] {
        assert!(!prompt.contains(hidden));
    }
    let resolve = json!({"op":"resolve","room":id,"request":request,
                         "action":"once","text":approved,"rule":""});
    bob.deny(PEOPLE, &resolve).await;
    owner.post(PEOPLE, &resolve).await;
    owner.deny(PEOPLE, &preview).await;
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
    owner.post(SOCIAL, &share(&bob, &[])).await;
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
