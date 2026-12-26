use super::*;

fn member<'a>(timeline: &'a Value, owner: &Device) -> &'a Value {
    timeline["members"]
        .as_array()
        .expect("members")
        .iter()
        .find(|m| m["id"] == owner.user)
        .expect("participant")
}

#[tokio::test]
async fn every_bot_needs_the_whole_audience_before_any_new_grant_survives() {
    let (harness, _home) = start().await;
    let (alice, bob, carol) = trio(&harness).await;
    let [scout, guide] = bots(&alice, ["Scout", "Guide"]).await;
    let [maps, planner, journal] = bots(&bob, ["Maps", "Planner", "Journal"]).await;
    assert_eq!(scout, maps);
    assert_eq!(guide, planner);
    let old_scout = grant(&scout, true, "Never give exact addresses.");
    let old_guide = grant(&guide, true, "Do not name past clients.");
    alice.post(SOCIAL, &share(&bob, &[&old_scout])).await;
    alice.post(SOCIAL, &share(&carol, &[&old_guide])).await;
    let routes = grant(&maps, false, "Public trails only.");
    let dates = grant(&planner, true, "Only next week.");
    bob.post(SOCIAL, &share(&alice, &[&routes, &dates])).await;
    bob.post(SOCIAL, &share(&carol, &[&routes])).await;

    let group = json!({"op":"chat", "title":"Trip", "bot_id":null, "bot_ids":[guide, scout],
        "members":[{"user":bob.user, "bot_id":null, "bot_ids":[planner, maps]},
                   {"user":carol.user, "bot_id":null}],
        "shares":[{"bot_id":guide, "users":[bob.user], "rules":"Hikes only."},
                  {"bot_id":scout, "users":[carol.user], "rules":"Public parks only."}]});
    let before = alice.get(SOCIAL).await;
    // Alice owns the same bot number and grants it, but Bob hasn't granted Planner to Carol.
    alice.deny(SOCIAL, &group).await;
    assert_eq!(alice.get(SOCIAL).await, before);
    assert_eq!(
        contact(&bob.get(SOCIAL).await, &carol)["sharing"],
        json!([routes])
    );
    let restricted = grant(&planner, false, "No weekends.");
    bob.post(SOCIAL, &share(&carol, &[&routes, &restricted]))
        .await;

    // Reject stale consent, incomplete grants and attempts to share a bot from another workspace.
    for shares in [
        json!([group["shares"][1]]),
        json!([group["shares"][1], {"bot_id":guide, "users":[carol.user,bob.user], "rules":"Replace"}]),
        json!([group["shares"][0], group["shares"][1], group["shares"][0]]),
    ] {
        let mut bad = group.clone();
        bad["shares"] = shares;
        alice.deny(SOCIAL, &bad).await;
    }
    let mut foreign = group.clone();
    foreign["bot_ids"][0] = journal.clone();
    foreign["shares"][0] = json!({"bot_id":journal,"users":[bob.user,carol.user],"rules":""});
    alice.deny(SOCIAL, &foreign).await;
    let mut mixed = group.clone();
    mixed["share"] = json!({"users":[bob.user],"rules":""});
    alice.deny(SOCIAL, &mixed).await;
    assert_eq!(alice.get(SOCIAL).await, before);
    assert_eq!(carol.get(PEOPLE).await["rooms"], json!([]));

    let id = &alice.post(SOCIAL, &group).await["room"];
    let after = alice.get(SOCIAL).await;
    assert_eq!(
        contact(&after, &bob)["sharing"],
        json!([old_scout, grant(&guide, false, "Hikes only.")])
    );
    assert_eq!(
        contact(&after, &carol)["sharing"],
        json!([grant(&scout, false, "Public parks only."), old_guide])
    );
    alice.deny(SOCIAL, &group).await;
    carol
        .post(PEOPLE, &send(id, None, "Meet here", false))
        .await;
    for viewer in [&alice, &bob, &carol] {
        let snapshot = viewer.get(PEOPLE).await;
        let timeline = room(&snapshot, id);
        assert_eq!(timeline["members"].as_array().expect("people").len(), 3);
        let mine = member(timeline, &alice);
        assert_eq!(mine["bot"], Value::Null);
        assert_eq!(mine["allow_bots"], false);
        assert_eq!(
            mine["bots"],
            json!([
                {"id":scout,"name":"Scout","allow_bots":viewer.user == bob.user},
                {"id":guide,"name":"Guide","allow_bots":viewer.user == carol.user}
            ])
        );
        assert_eq!(
            member(timeline, &bob)["bots"],
            json!([
                {"id":maps,"name":"Maps","allow_bots":false},
                {"id":planner,"name":"Planner","allow_bots":viewer.user == alice.user}
            ])
        );
        assert!(member(timeline, &carol).get("bots").is_none());
        assert_eq!(timeline["messages"][0]["text"], "Meet here");
        let visible = snapshot.to_string();
        for private in [
            "Journal",
            "Hikes only.",
            "Only next week.",
            "Do not name past clients.",
        ] {
            assert!(!visible.contains(private));
        }
    }

    // Removing just Bob's second grant to a silent listener closes the whole room for good.
    bob.post(SOCIAL, &share(&carol, &[&routes])).await;
    bob.post(SOCIAL, &share(&carol, &[&routes, &restricted]))
        .await;
    alice.deny(PEOPLE, &send(id, None, "Too late", false)).await;
    let history = carol.get(PEOPLE).await;
    assert_eq!(room(&history, id)["status"], "closed");
    assert_eq!(room(&history, id)["messages"][0]["text"], "Meet here");
    finish(harness).await;
}

#[tokio::test]
async fn direct_chats_and_all_targets_distinguish_every_owner_and_bot() {
    let (harness, _home) = start().await;
    let alice = Device::owner(&harness).await;
    let bob = alice.invite("bob").await;
    friends(&alice, &bob, "bob").await;
    let mine = bots(&alice, ["Scout", "Guide", "Maps", "Planner", "Artist"]).await;
    let his = bots(&bob, ["Scout", "Guide", "Maps", "Planner"]).await;
    let outgoing = mine.each_ref().map(|id| grant(id, false, ""));
    let incoming = his.each_ref().map(|id| grant(id, false, ""));
    alice.post(SOCIAL, &share(&bob, &outgoing.each_ref())).await;
    bob.post(SOCIAL, &share(&alice, &incoming.each_ref())).await;
    let chat = |peer: &Device, own: &[Value], other: &[Value]| {
        json!({"op":"chat", "title":"",
        "bot_id":null, "bot_ids":own,"members":[{"user":peer.user,"bot_id":null,"bot_ids":other}]})
    };
    // Eight bots are independent of the two humans. All nine have grants.
    alice.deny(SOCIAL, &chat(&bob, &mine, &his)).await;
    let selected = &mine[..4];
    let room_request = chat(&bob, selected, &his);
    for ids in [
        json!(null),
        json!([his[0]]),
        json!([his[0], his[0]]),
        json!([0, his[1]]),
    ] {
        let mut bad = room_request.clone();
        bad["members"][0]["bot_ids"] = ids;
        alice.deny(SOCIAL, &bad).await;
    }
    let mut mixed = room_request.clone();
    mixed["bot_id"] = mine[0].clone();
    alice.deny(SOCIAL, &mixed).await;
    let mut duplicate = room_request.clone();
    duplicate["members"] =
        json!([{"user":bob.user,"bot_id":his[0]}, {"user":bob.user,"bot_id":his[1]}]);
    alice.deny(SOCIAL, &duplicate).await;
    let mut reverse = chat(&alice, &his, selected);
    reverse["bot_ids"].as_array_mut().expect("own").reverse();
    reverse["members"][0]["bot_ids"]
        .as_array_mut()
        .expect("friend")
        .reverse();
    let (opened, reopened) = tokio::join!(
        alice.post(SOCIAL, &room_request),
        bob.post(SOCIAL, &reverse)
    );
    assert_eq!(opened, reopened);
    let mut changed = room_request.clone();
    changed["bot_ids"][3] = mine[4].clone();
    let other = alice.post(SOCIAL, &changed).await;
    assert_ne!(opened, other);

    let id = &opened["room"];
    let mut all = send(id, None, "Which route?", false);
    let targets: Vec<_> = [(&alice, selected), (&bob, his.as_slice())]
        .into_iter()
        .flat_map(|(owner, ids)| {
            ids.iter()
                .map(move |bot| json!({"user":owner.user,"bot_id":bot}))
        })
        .collect();
    all["targets"] = json!(targets);
    for last in [
        targets[0].clone(),
        json!({"user":bob.user}),
        json!({"user":alice.user,"bot_id":mine[4]}),
    ] {
        let mut bad = all.clone();
        bad["targets"][7] = last;
        alice.deny(PEOPLE, &bad).await;
    }
    for (field, value) in [
        ("target", json!(bob.user)),
        ("target_bot", his[0].clone()),
        ("author_bot", mine[0].clone()),
        ("via_bot", json!(true)),
    ] {
        let mut bad = all.clone();
        bad[field] = value;
        alice.deny(PEOPLE, &bad).await;
    }
    assert_eq!(room(&bob.get(PEOPLE).await, id)["messages"], json!([]));
    alice.post(PEOPLE, &all).await;
    let snapshot = bob.get(PEOPLE).await;
    let messages = room(&snapshot, id)["messages"].as_array().expect("batch");
    assert_eq!(messages.len(), targets.len());
    let batch = messages[0]["batch"].as_str().expect("common batch ID");
    assert_eq!(batch.len(), 32);
    assert!(batch.bytes().all(|b| b.is_ascii_hexdigit()));
    for target in targets {
        let question = messages
            .iter()
            .find(|msg| msg["target"] == target["user"] && msg["target_bot"] == target["bot_id"])
            .expect("addressed bot");
        assert_eq!(question["batch"], batch);
        assert_eq!(question["author"], alice.user);
        assert_eq!(question["text"], "Which route?");
        assert_eq!(question["via_bot"], false);
        assert!(question.get("author_bot").is_none());
    }
    assert_eq!(room(&snapshot, &other["room"])["messages"], json!([]));
    let keep = [&outgoing[0], &outgoing[1], &outgoing[2], &outgoing[4]];
    alice.post(SOCIAL, &share(&bob, &keep)).await;
    bob.deny(PEOPLE, &send(id, None, "Closed", false)).await;
    bob.post(PEOPLE, &send(&other["room"], None, "Still open", false))
        .await;
    finish(harness).await;
}
