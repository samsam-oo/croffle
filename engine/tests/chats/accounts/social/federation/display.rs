//! Display-only labels must not change a federated post or its ordered echo.

use super::*;

#[tokio::test]
async fn friend_prompts_and_review_show_labels_but_both_servers_keep_exact_posts() {
    let (a, b) = connected().await;
    let (alice, bob) = (&a.owner, &b.owner);
    let [guide] = bots(bob, ["Guide"]).await;
    configure(bob, &[&guide], &b.harness.pool, &b.fakes, "", TOKEN_A).await;
    bob.post(SOCIAL, &grant(alice, &[&guide])).await;
    exchange(&b, &a).await;
    let mut chat = fresh(bob);
    chat["members"][0]["bot_id"] = guide.clone();
    let id = &alice.post(SOCIAL, &chat).await["room"];
    exchange(&a, &b).await;

    let earlier = "Earlier #[42:%23%5B7:inner%5D] #[01:literal]";
    alice.post(PEOPLE, &send(id, None, earlier, false)).await;
    let question = "Read #[9223372036854775807:제목%40bot%25]";
    let reply = "Reply #[51:답%2540]";
    b.fakes
        .review(&json!({"kind":"reply", "text":reply}).to_string());
    alice
        .post(PEOPLE, &send(id, Some(bob), question, false))
        .await;
    exchange(&a, &b).await;

    let turns = b.fakes.lines("review-codex-alpha");
    let shown = answers::disclosed(&turns[0]);
    assert_eq!(shown[0]["question"]["text"], "Read #제목@bot%");
    assert!(
        shown
            .iter()
            .any(|line| { line["earlier"]["text"] == "Earlier ##[7:inner] #[01:literal]" })
    );
    for viewer in [alice, bob] {
        let snapshot = viewer.get(PEOPLE).await;
        let messages = room(&snapshot, id)["messages"].as_array().expect("posts");
        assert_eq!(messages[0]["text"], earlier);
        assert_eq!(messages[1]["text"], question);
        assert_eq!(messages[2]["text"], reply);
        assert_eq!(room(&snapshot, id)["status"], "active");
    }

    // The guest's previous reply returns in history, decoded only for the
    // prompt. A confirmation still binds to the exact stored question.
    b.fakes.ask_owner("");
    alice
        .post(PEOPLE, &send(id, Some(bob), question, false))
        .await;
    exchange(&a, &b).await;
    let turns = b.fakes.lines("review-codex-alpha");
    let shown = answers::disclosed(&turns[1]);
    assert!(
        shown
            .iter()
            .any(|line| line["earlier"]["text"] == "Reply #답%40")
    );
    let snapshot = alice.get(PEOPLE).await;
    let offer = room(&snapshot, id)["messages"][4]["id"].clone();
    alice
        .post(PEOPLE, &json!({"op":"confirm", "room":id, "offer":offer}))
        .await;
    exchange(&a, &b).await;
    let pending = bob.get(PEOPLE).await;
    assert_eq!(pending["pending"][0]["question"], "Read #제목@bot%");
    let posts: Value = sqlx::query_scalar(
        "SELECT croffle.room_document(timeline, past)->'messages' \
         FROM croffle.local_rooms WHERE id = $1",
    )
    .bind(id.as_str())
    .fetch_one(&b.harness.pool)
    .await
    .expect("stored posts");
    assert_eq!(posts[1]["text"], question);
    assert_eq!(posts[3]["text"], question);

    // /friends lists an already bounded SQL title. Its last token must not
    // reveal even a prefix of the local chat number.
    let mut private = dm(bob);
    private["direct"] = json!(true);
    private["members"][0]["bot_id"] = guide;
    let private = &alice.post(SOCIAL, &private).await["room"];
    exchange(&a, &b).await;
    let first_line = format!("#[42:{}]", "긴".repeat(100));
    alice
        .post(PEOPLE, &send(private, Some(bob), &first_line, false))
        .await;
    let scout = alice.bot("Scout").await;
    let bot = alice.get("/api/bots").await[0]["id"]
        .as_i64()
        .expect("Scout");
    let asker = super::super::questions::Asker {
        state: &a.state,
        pool: &a.harness.pool,
        device: alice,
    };
    let turn = asker
        .begin(
            scout["session_id"].as_i64().expect("Scout chat"),
            bot,
            "List chats",
        )
        .await;
    let listed = asker
        .tool(turn, "/friends {\"op\":\"list\"}")
        .await
        .expect("friend chats");
    let listed: Value = serde_json::from_str(&listed).expect("friend list");
    let title = listed["bots"][0]["chats"][0]["title"]
        .as_str()
        .expect("private title");
    assert_eq!(title, "Guide");
    asker.end(turn).await;
    a.finish().await;
    b.finish().await;
}
