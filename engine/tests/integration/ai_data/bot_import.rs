use serde_json::{Value, json};

use super::{Engine, JSON, Provider, TOKEN_A, attempts, body, roster_rows, support};

const IMPORT: &str = "/api/bots/import";

fn skill(title: &str) -> Value {
    json!({"title":title,"summary":"Review a change","content":"Read the diff."})
}

/// Documents, versions, pictures, approvals, and enabled skills.
type Stored = (i64, i64, i64, i64, i64);

async fn rows(engine: &Engine) -> ((i64, i64, i64, i64), Stored) {
    let stored = sqlx::query_as(
        "SELECT (SELECT count(*) FROM croffle.documents), \
                (SELECT count(*) FROM croffle.document_versions), \
                (SELECT count(*) FROM croffle.chat_images), \
                (SELECT count(*) FROM croffle.approvals), \
                (SELECT count(*) FROM croffle.skill_activations)",
    )
    .fetch_one(&engine.pool)
    .await
    .expect("document rows");
    (roster_rows(&engine.pool).await, stored)
}

#[tokio::test]
async fn a_rejected_selection_leaves_no_bot_documents_or_events() {
    let engine = Engine::start().await;
    engine.add_bot("Existing").await;
    let account = engine.add_account("claude", "Claude").await;
    engine.sign_in(account, "claude", TOKEN_A).await;
    let before = rows(&engine).await;
    let bearer = format!("Authorization: Bearer {}", engine.key);
    let size = format!("Content-Length: {}", 32 * 1024 * 1024 + 1);
    support::request(engine.addr(), "POST", IMPORT, &[JSON, &bearer, &size])
        .await
        .assert_json(413, r#"{"error":"payload_too_large"}"#);
    let legacy = format!(
        r#"{{"name":"New","memory":"Keep"}}{}"#,
        " ".repeat(1024 * 1024)
    );
    engine
        .post(IMPORT, &legacy)
        .await
        .assert_json(413, r#"{"error":"payload_too_large"}"#);
    let secret = format!("{}\nsk-{}-{}", "가".repeat(3000), "proj", "Ab1".repeat(14));
    let too_long = format!("{}한", "é".repeat(32_767));
    let too_many: Vec<_> = (0..65).map(|n| skill(&format!("Step {n}"))).collect();
    for request in [
        json!({"name":"New"}),
        json!({"name":"New","skills":[]}),
        json!({"name":"New","skills":too_many}),
        json!({"name":"New","soul":" ","memory":"Keep"}),
        json!({"name":"New","soul":"Keep","memory":null}),
        json!({"name":"New","soul":"Keep","user":"Overwrite"}),
        json!({"name":"New","soul":"Keep","ai":null}),
        json!({"name":"New","soul":too_long,"memory":"Keep"}),
        json!({"name":"New","soul":"Keep","memory":too_long}),
        json!({"name":"New","memory":secret}),
        json!({"name":"New","soul":secret}),
    ] {
        engine
            .post(IMPORT, &request.to_string())
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
    }
    for (field, value) in [
        ("title", json!(" Review ")),
        ("title", json!("x".repeat(181))),
        ("summary", json!("é".repeat(257))),
        ("summary", json!(" ")),
        ("content", json!(too_long)),
        ("content", json!("\n")),
        ("content", json!(secret)),
        ("enabled", json!(true)),
    ] {
        let mut last = skill("Plan");
        last[field] = value;
        let request = json!({
            "name":"Rejected", "ai":{"account_id":account,"model":"opus"},
            "soul":"Be brief.", "memory":"Friday", "skills":[skill("Review"),last]
        });
        engine
            .post(IMPORT, &request.to_string())
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
    }
    assert_eq!(rows(&engine).await, before);
    engine.finish().await;
}

fn picture() -> Value {
    json!({"mime":"image/png","data":"iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAIAAAB7QOjdAAAADUlEQVR42mNg+M8ARAAHAAH/v/VSwQAAAABJRU5ErkJggg=="})
}

#[tokio::test]
async fn invalid_transcripts_and_notes_reject_the_entire_selection() {
    let engine = Engine::start().await;
    engine.add_bot("Existing").await;
    let before = rows(&engine).await;
    let secret = format!("sk-{}-{}", "proj", "Ab1".repeat(14));
    let message = json!({"role":"user","text":"Keep this","created_at_ms":0});
    let chat = json!({"title":"Earlier","messages":[message]});
    let note = json!({"title":"Decisions","content":"Meet on Friday."});
    let mut request = json!({
        "name":"Rejected","memory":"Friday","skills":[skill("Plan")],
        "notes":[note],"chats":[chat,chat]
    });
    for (field, value) in [
        ("role", json!("system")),
        ("role", json!("tool")),
        ("tool_calls", json!([])),
        (
            "images",
            json!([{"mime":"image/png","data":"bm90IGEgcGljdHVyZQ=="}]),
        ),
        ("images", json!([{"mime":"image/jpeg","data":"*invalid*"}])),
        ("images", Value::Array(vec![picture(); 7])),
        ("text", json!("")),
        ("text", json!("bad\u{0}text")),
        ("text", json!("é".repeat(524_289))),
        ("text", json!(secret)),
        ("created_at_ms", json!(-1)),
        ("created_at_ms", json!(0.5)),
    ] {
        let mut last = message.clone();
        last[field] = value;
        request["chats"][1] = json!({"title":"Later","messages":[message,last]});
        engine
            .post(IMPORT, &request.to_string())
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
    }
    for invalid in [
        json!({"title":"Later","messages":[]}),
        json!({"title":" ","messages":[message]}),
        json!({"title":"한".repeat(81),"messages":[message]}),
        json!({"title":secret,"messages":[message]}),
    ] {
        request["chats"][1] = invalid;
        engine
            .post(IMPORT, &request.to_string())
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
    }
    request["chats"] = json!([chat]);
    for invalid in [
        json!({"title":" ","content":"Text"}),
        json!({"title":"한".repeat(181),"content":"Text"}),
        json!({"title":secret,"content":"Text"}),
        json!({"title":"Later","content":secret}),
        json!({"title":"Later","content":"é".repeat(32_769)}),
    ] {
        request["notes"] = json!([note, invalid]);
        engine
            .post(IMPORT, &request.to_string())
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
    }
    for (field, item) in [("notes", note), ("chats", chat)] {
        let mut many = json!({"name":"Rejected"});
        many[field] = Value::Array(
            (0..513)
                .map(|index| {
                    let mut entry = item.clone();
                    entry["title"] = json!(format!("Entry {index}"));
                    entry
                })
                .collect(),
        );
        engine
            .post(IMPORT, &many.to_string())
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
    }
    let many = message.to_string();
    // Across chats, not just per chat. Keep a single serialized batch.
    let batch = format!("{many},").repeat(49_999);
    let request = format!(
        r#"{{"name":"Rejected","chats":[{{"title":"One","messages":[{batch}{many}]}},{{"title":"Two","messages":[{many}]}}]}}"#
    );
    engine
        .post(IMPORT, &request)
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);
    assert_eq!(rows(&engine).await, before);
    engine.finish().await;
}

#[tokio::test]
async fn failure_writing_the_last_conversation_rolls_back_the_whole_import() {
    let engine = Engine::start().await;
    let before = rows(&engine).await;
    sqlx::query("ALTER TABLE croffle.event_records ADD CHECK (kind <> 'import_assistant')")
        .execute(&engine.pool)
        .await
        .expect("reject a later event in the isolated database");
    let request = json!({
        "name":"Rejected","memory":"Friday","skills":[skill("Plan")],
        "notes":[{"title":"Earlier","content":"Good morning"}],
        "chats":[
            {"title":"First","messages":[{"role":"user","text":"Hello","created_at_ms":1,"images":[picture()]}]},
            {"title":"Last","messages":[{"role":"assistant","text":"Hi","created_at_ms":2}]}
        ]
    });
    let response = engine.post(IMPORT, &request.to_string()).await;
    assert!((500..600).contains(&response.status), "{response:?}");
    assert_eq!(rows(&engine).await, before);
    engine.finish().await;
}

#[tokio::test]
async fn history_or_notes_alone_can_create_a_bot_without_starting_a_turn() {
    let engine = Engine::start().await;
    let command = r#"/schedule {"op":"create","kind":"reminder","text":"hello","after_seconds":5}"#;
    for request in [
        json!({"name":"Archive","chats":[{"title":"Imported","messages":[
            {"role":"user","text":"/run pwd","created_at_ms":0},
            {"role":"assistant","text":command,"created_at_ms":1}
        ]}]}),
        json!({"name":"Notebook","notes":[{"title":"한".repeat(180),"content":"é".repeat(32_768)}]}),
    ] {
        let response = engine.post(IMPORT, &request.to_string()).await;
        assert_eq!(response.status, 201, "{response:?}");
    }
    let actions: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM croffle.approvals), \
                (SELECT count(*) FROM croffle.schedules), \
                (SELECT count(*) FROM croffle.events WHERE kind IN \
                 ('user', 'assistant', 'ai_started', 'ai_tool', 'approval_requested'))",
    )
    .fetch_one(&engine.pool)
    .await
    .expect("live actions");
    assert_eq!(actions, (0, 0, 0));
    engine.finish().await;
}

#[tokio::test]
async fn a_skills_only_import_and_its_model_are_saved_together() {
    let engine = Engine::start().await;
    let account = engine.add_account("claude", "Claude").await;
    let before = rows(&engine).await;
    let mut skills: Vec<_> = (0..64).map(|n| skill(&format!("Step {n}"))).collect();
    skills[0]["content"] = json!("é".repeat(4096));
    let request = |id: i64| {
        json!({"name":"Finch","ai":{"account_id":id,"model":"opus"},"skills":skills}).to_string()
    };
    engine
        .post(IMPORT, &request(account + 1))
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);
    let request = request(account);
    engine
        .post(IMPORT, &request)
        .await
        .assert_json(409, r#"{"error":"conflict"}"#);
    assert_eq!(rows(&engine).await, before);

    engine.sign_in(account, "claude", TOKEN_A).await;
    let response = engine.post(IMPORT, &request).await;
    assert_eq!(response.status, 201, "{response:?}");
    let session = body(&response)["session_id"].as_i64().expect("session");
    let bot = sqlx::query_scalar("SELECT bot_id FROM croffle.sessions WHERE id = $1")
        .bind(session)
        .fetch_one(&engine.pool)
        .await
        .expect("bot of the new session");
    assert_eq!(
        attempts(&engine.pool, bot).await,
        [(account, Provider::Claude, "opus".to_owned(), 0)]
    );
    let list = json!({"op":"list","section":"skills","bot_id":bot,"q":"","offset":0,"limit":1});
    let response = engine.post("/api/bots/profile", &list.to_string()).await;
    assert_eq!(body(&response)["total"], 64);
    let (_, (.., enabled)) = rows(&engine).await;
    assert_eq!(enabled, 64);
    engine.finish().await;
}
