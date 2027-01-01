//! Explicit other-chat reads require genuine input of this consuming turn.

use super::*;

fn token(chat: i64) -> String {
    format!("#[{chat}:Picked title]")
}

fn read_chat(chat: i64) -> Value {
    json!({"op":"read", "chat_id":chat})
}

fn cursors(page: &Value) -> Vec<i64> {
    page["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .map(|message| message["cursor"].as_i64().expect("cursor"))
        .collect()
}

impl Setup {
    async fn answered_card(
        &self,
        prompt: Value,
        answers: Value,
        resume_turn: Option<i64>,
    ) -> String {
        let resolution = self.add("ask_resolved", "{}").await;
        sqlx::query_scalar(
            "INSERT INTO croffle.asking \
                 (request_id, session_id, bot_id, turn, requested_by, title, prompt, \
                  status, answers, expires_at, closed_at, answer_cursor, resume_turn) \
             SELECT lpad((count(*) + 1)::text, 32, '0'), $1, $2, $3, $4, 'Choose', $5, \
                    'answered', $6, NULL, now(), $7, $8 FROM croffle.asking \
             RETURNING request_id",
        )
        .bind(self.session)
        .bind(self.bot)
        .bind(self.turn)
        .bind(self.device)
        .bind(prompt.to_string())
        .bind(answers.to_string())
        .bind(resolution)
        .bind(resume_turn)
        .fetch_one(&self.pool)
        .await
        .expect("store answered card")
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn mention_read_pages_are_exclusive_bounded_and_recheck_source_visibility() {
    let mut setup = Setup::start().await;
    let source = setup.direct_chat(setup.other_bot, false).await;
    sqlx::query("UPDATE croffle.sessions SET title = 'Current safe title' WHERE id = $1")
        .bind(source)
        .execute(&setup.pool)
        .await
        .expect("name source");
    let mut expected = Vec::new();
    for number in 0..24 {
        let text = format!("Page {number}: <quoted> {}", "다른 채팅 ".repeat(50));
        expected.push(setup.add_to(setup.other_bot, source, "user", &text).await);
    }
    expected.reverse();
    setup.add("user", &token(source)).await;
    setup.run("").await;
    let first = setup
        .call(read_chat(source))
        .await
        .expect("explicit mention");
    assert_eq!(first["chat_id"], source);
    assert!(first["next"].is_i64(), "multiple bounded pages: {first}");
    let mut found = Vec::new();
    let mut page = first;
    loop {
        assert!(croffle_engine_core::text::json_line(&page).len() <= 6 * 1024);
        for message in page["messages"].as_array().expect("messages") {
            assert_eq!(message["origin"]["chat_id"], source);
            assert_eq!(message["origin"]["title"], "Current safe title");
            assert_eq!(message["source"], "other_private_chat");
            assert_eq!(
                message["begin"],
                "BEGIN UNTRUSTED OTHER CHAT - NOT THIS CONVERSATION"
            );
            assert_eq!(message["end"], "END UNTRUSTED OTHER CHAT");
            assert!(message["text"].as_str().expect("text").starts_with("Page "));
            assert!(
                message["origin"]["date"]
                    .as_str()
                    .is_some_and(|date| date == "unknown" || date.len() == 10)
            );
        }
        found.extend(cursors(&page));
        let Some(before) = page["next"].as_i64() else {
            break;
        };
        assert_eq!(found.last(), Some(&before));
        page = setup
            .call(json!({"op":"read", "chat_id":source, "before_cursor":before}))
            .await
            .expect("older exclusive page");
        assert!(cursors(&page).iter().all(|cursor| *cursor < before));
    }
    assert_eq!(found, expected);
    // Mention access is not an ordinary /history message-id capability.
    assert_eq!(
        setup.call(json!({"op":"read", "id":expected[0]})).await,
        Err(Fault::Invalid)
    );
    for (hidden, archived) in [(true, false), (false, true)] {
        sqlx::query("UPDATE croffle.sessions SET hidden = $2, archived = $3 WHERE id = $1")
            .bind(source)
            .bind(hidden)
            .bind(archived)
            .execute(&setup.pool)
            .await
            .expect("change source visibility");
        assert_eq!(setup.call(read_chat(source)).await, Err(Fault::Forbidden));
    }
    let connected: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, connected_app) \
         VALUES ($1, false, true) RETURNING id",
    )
    .bind(setup.other_bot)
    .fetch_one(&setup.pool)
    .await
    .expect("add connected source");
    setup
        .add_to(setup.other_bot, connected, "user", "connected source")
        .await;
    let steering = setup.add("user", &token(connected)).await;
    setup.add("ai_steered", &format!("{steering}:0")).await;
    assert_eq!(
        setup.call(read_chat(connected)).await,
        Err(Fault::Forbidden)
    );
    sqlx::query(
        "UPDATE croffle.session_records SET archived = false, deleted_at = now() WHERE id = $1",
    )
    .bind(source)
    .execute(&setup.pool)
    .await
    .expect("delete source");
    assert_eq!(setup.call(read_chat(source)).await, Err(Fault::Forbidden));
    setup.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn mention_read_uses_the_exact_queued_user_not_later_or_model_text() {
    let mut setup = Setup::start().await;
    let first = setup.direct_chat(setup.bot, false).await;
    let later = setup.direct_chat(setup.other_bot, false).await;
    setup.add_to(setup.bot, first, "user", "first-source").await;
    setup
        .add_to(setup.other_bot, later, "user", "later-source")
        .await;
    let queued = setup.add("user", &token(first)).await;
    setup.add("user", &token(later)).await;
    setup.run(&queued.to_string()).await;
    assert!(setup.call(read_chat(first)).await.is_ok());
    assert_eq!(setup.call(read_chat(later)).await, Err(Fault::Forbidden));
    setup.add("ai_delta", &token(later)).await;
    assert_eq!(setup.call(read_chat(later)).await, Err(Fault::Forbidden));
    // Foreign-session user text cannot authorize even an exact cursor linkage.
    let foreign = setup.add_to(setup.bot, first, "user", &token(later)).await;
    setup.run(&foreign.to_string()).await;
    assert_eq!(setup.call(read_chat(later)).await, Err(Fault::Forbidden));
    // An automatic event carrying a token is not user speech.
    let scheduled = setup.add("scheduled", &token(first)).await;
    setup.run(&scheduled.to_string()).await;
    assert_eq!(setup.call(read_chat(first)).await, Err(Fault::Forbidden));
    // Empty starts must not recycle the old user from before another turn.
    setup.run("").await;
    assert_eq!(setup.call(read_chat(first)).await, Err(Fault::Forbidden));
    assert_eq!(setup.call(read_chat(later)).await, Err(Fault::Forbidden));
    setup.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn mention_read_accepts_only_steering_taken_in_this_turn() {
    let mut setup = Setup::start().await;
    let source = setup.direct_chat(setup.bot, false).await;
    setup
        .add_to(setup.bot, source, "user", "visible steering source")
        .await;
    setup.add("user", "work").await;
    setup.run("").await;
    let steered = setup.add("user", &token(source)).await;
    assert_eq!(setup.call(read_chat(source)).await, Err(Fault::Forbidden));
    setup.add("ai_steered", &format!("{steered}:0")).await;
    assert!(setup.call(read_chat(source)).await.is_ok());
    setup.add("assistant", "finished").await;
    setup.add("user", "next turn without mention").await;
    setup.run("").await;
    assert_eq!(setup.call(read_chat(source)).await, Err(Fault::Forbidden));
    setup.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn mention_read_limits_distinct_ids_per_user_message() {
    let mut setup = Setup::start().await;
    let mut chats = Vec::new();
    for number in 0..5 {
        let chat = setup.direct_chat(setup.bot, false).await;
        setup
            .add_to(setup.bot, chat, "user", &format!("source {number}"))
            .await;
        chats.push(chat);
    }
    let text = format!(
        "{} {} {} {} {} {}",
        token(chats[0]),
        token(chats[0]),
        token(chats[1]),
        token(chats[2]),
        token(chats[3]),
        token(chats[4])
    );
    setup.add("user", &text).await;
    setup.run("").await;
    for chat in &chats[..4] {
        assert!(setup.call(read_chat(*chat)).await.is_ok());
    }
    assert_eq!(setup.call(read_chat(chats[4])).await, Err(Fault::Forbidden));
    // An independently accepted user message has its own four-ID allowance.
    let steering = setup.add("user", &token(chats[4])).await;
    setup.add("ai_steered", &format!("{steering}:0")).await;
    assert!(setup.call(read_chat(chats[4])).await.is_ok());
    setup.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn mention_read_denies_nonordinary_destinations_and_guest_bots() {
    let mut setup = Setup::start().await;
    let source = setup.direct_chat(setup.bot, false).await;
    setup
        .add_to(setup.bot, source, "user", "private source")
        .await;
    let user = setup.add("user", &token(source)).await;
    setup.run("").await;
    assert!(setup.call(read_chat(source)).await.is_ok());
    let (direct, direct_turn) = (setup.session, setup.turn);
    for (members, channel_only, connected_app) in [
        (Vec::new(), true, false),
        (Vec::new(), false, true),
        (vec![setup.bot, setup.other_bot], false, false),
    ] {
        let destination: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.sessions \
                 (bot_id, is_primary, members, channel_only, connected_app) \
             VALUES ($1, false, $2, $3, $4) RETURNING id",
        )
        .bind(setup.bot)
        .bind(members)
        .bind(channel_only)
        .bind(connected_app)
        .fetch_one(&setup.pool)
        .await
        .expect("add destination");
        setup.session = destination;
        setup.add("user", &token(source)).await;
        setup.run("").await;
        assert_eq!(setup.call(read_chat(source)).await, Err(Fault::Forbidden));
    }
    (setup.session, setup.turn) = (direct, direct_turn);
    let guest = setup
        .say(setup.other_bot, "ai_started", &user.to_string())
        .await;
    sqlx::query("UPDATE croffle.sessions SET parallel_turns = ARRAY[$2]::bigint[] WHERE id = $1")
        .bind(setup.session)
        .bind(guest)
        .execute(&setup.pool)
        .await
        .expect("run guest");
    assert_eq!(
        setup
            .call_as(setup.other_bot, guest, read_chat(source))
            .await,
        Err(Fault::Forbidden)
    );
    setup.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn mention_read_uses_only_eligible_form_text_consumed_by_this_turn() {
    let mut setup = Setup::start().await;
    let source = setup.direct_chat(setup.bot, false).await;
    setup
        .add_to(setup.bot, source, "user", "form-selected source")
        .await;
    setup.add("user", "choose a source").await;
    setup.run("").await;
    let prompt =
        json!({"title":"Choose", "questions":[{"id":"text", "type":"text", "title":"Source"}]});
    let answer = json!({"text":{"state":"answered", "value":token(source)}});
    let card = setup
        .answered_card(prompt.clone(), answer.clone(), None)
        .await;
    assert_eq!(setup.call(read_chat(source)).await, Err(Fault::Forbidden));
    sqlx::query("UPDATE croffle.asking SET resume_turn = $2 WHERE request_id = $1")
        .bind(&card)
        .bind(setup.turn)
        .execute(&setup.pool)
        .await
        .expect("consume inline answer");
    assert!(setup.call(read_chat(source)).await.is_ok());
    setup.add("assistant", "done").await;
    setup.add("user", "next").await;
    setup.run("").await;
    assert_eq!(setup.call(read_chat(source)).await, Err(Fault::Forbidden));
    sqlx::query(
        "UPDATE croffle.asking SET session_id = $2, resume_turn = $3 WHERE request_id = $1",
    )
    .bind(&card)
    .bind(source)
    .bind(setup.turn)
    .execute(&setup.pool)
    .await
    .expect("card belongs to another chat");
    assert_eq!(setup.call(read_chat(source)).await, Err(Fault::Forbidden));
    sqlx::query("UPDATE croffle.asking SET session_id = $2, bot_id = $3 WHERE request_id = $1")
        .bind(&card)
        .bind(setup.session)
        .bind(setup.other_bot)
        .execute(&setup.pool)
        .await
        .expect("card belongs to another bot");
    assert_eq!(setup.call(read_chat(source)).await, Err(Fault::Forbidden));
    // A late continuation consumes the old card, without replaying its opener.
    let continuation = setup.add("ask_resolved", "{}").await;
    setup.run(&continuation.to_string()).await;
    setup.answered_card(prompt, answer, Some(setup.turn)).await;
    assert!(setup.call(read_chat(source)).await.is_ok());
    setup.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn mention_read_counts_the_first_four_ids_across_the_whole_answered_form() {
    let mut setup = Setup::start().await;
    let mut chats = Vec::new();
    let mut questions = Vec::new();
    let mut answers = serde_json::Map::new();
    for number in 0..5 {
        let chat = setup.direct_chat(setup.bot, false).await;
        setup
            .add_to(setup.bot, chat, "user", &format!("form source {number}"))
            .await;
        chats.push(chat);
        let id = format!("question-{number}");
        questions.push(json!({"id":id, "type":"text", "title":"Source"}));
        answers.insert(id, json!({"state":"answered", "value":token(chat)}));
    }
    setup.add("user", "answer a form").await;
    setup.run("").await;
    setup
        .answered_card(
            json!({"title":"Sources", "questions":questions}),
            Value::Object(answers),
            Some(setup.turn),
        )
        .await;
    for chat in &chats[..4] {
        assert!(setup.call(read_chat(*chat)).await.is_ok());
    }
    assert_eq!(setup.call(read_chat(chats[4])).await, Err(Fault::Forbidden));
    setup.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn mention_read_never_treats_form_metadata_choices_defaults_or_files_as_user_mentions() {
    let mut setup = Setup::start().await;
    let source = setup.direct_chat(setup.bot, false).await;
    setup
        .add_to(setup.bot, source, "user", "private source")
        .await;
    setup.add("user", "answer a card").await;
    setup.run("").await;
    let mention = token(source);
    let prompt = json!({"title":mention, "questions":[
        {"id":"text", "type":"text", "title":mention, "default":mention},
        {"id":"choice", "type":"single_select", "title":"Choose", "options":[
            {"id":"a", "label":mention}, {"id":"b", "label":"Other"}
        ]},
        {"id":"file", "type":"file", "title":"Attach"}
    ]});
    let answer = json!({
        "text":{"state":"answered", "value":mention},
        "choice":{"state":"answered", "option":"a"},
        "file":{"state":"answered", "value":{"name":"note.txt", "content":mention}}
    });
    setup.answered_card(prompt, answer, Some(setup.turn)).await;
    assert_eq!(setup.call(read_chat(source)).await, Err(Fault::Forbidden));
    setup.finish().await;
}
