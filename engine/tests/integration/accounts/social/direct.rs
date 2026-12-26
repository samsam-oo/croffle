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
            json!([{"user":owner.user,"bot_id":null,"bot_ids":[guide,scout]}]),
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
    delegate["share"] = json!({"users":[owner.user], "rules":"Weekdays only."});
    bob.deny(SOCIAL, &delegate).await;
    assert_eq!(
        contact(&bob.get(SOCIAL).await, &owner)["sharing"],
        json!([])
    );
    bob.post(SOCIAL, &share(&owner, &[&grant(&mine, false, "")]))
        .await;
    delegate.as_object_mut().expect("chat").remove("share");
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
