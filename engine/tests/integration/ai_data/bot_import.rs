use serde_json::{Value, json};

use super::{Engine, JSON, Provider, TOKEN_A, attempts, body, roster_rows, support};

const IMPORT: &str = "/api/bots/import";

fn skill(title: &str) -> Value {
    json!({"title":title,"summary":"Review a change","content":"Read the diff."})
}

async fn rows(engine: &Engine) -> ((i64, i64, i64, i64), i64, i64) {
    let (documents, versions) = sqlx::query_as::<_, (i64, i64)>(
        "SELECT (SELECT count(*) FROM croffle.documents), \
                (SELECT count(*) FROM croffle.document_versions)",
    )
    .fetch_one(&engine.pool)
    .await
    .expect("document rows");
    (roster_rows(&engine.pool).await, documents, versions)
}

#[tokio::test]
async fn a_rejected_selection_leaves_no_bot_documents_or_events() {
    let engine = Engine::start().await;
    engine.add_bot("Existing").await;
    let account = engine.add_account("claude", "Claude").await;
    engine.sign_in(account, "claude", TOKEN_A).await;
    let before = rows(&engine).await;
    let bearer = format!("Authorization: Bearer {}", engine.key);
    let size = format!("Content-Length: {}", 1024 * 1024 + 1);
    support::request(engine.addr(), "POST", IMPORT, &[JSON, &bearer, &size])
        .await
        .assert_json(413, r#"{"error":"payload_too_large"}"#);
    let secret = format!("sk-{}-{}", "proj", "Ab1".repeat(14));
    let too_many: Vec<_> = (0..65).map(|n| skill(&format!("Step {n}"))).collect();
    for request in [
        json!({"name":"New"}),
        json!({"name":"New","skills":[]}),
        json!({"name":"New","skills":too_many}),
        json!({"name":"New","soul":" ","memory":"Keep"}),
        json!({"name":"New","soul":"Keep","memory":null}),
        json!({"name":"New","soul":"Keep","user":"Overwrite"}),
        json!({"name":"New","soul":"Keep","ai":null}),
        json!({"name":"New","soul":"é".repeat(4097)}),
        json!({"name":"New","memory":"é".repeat(4097)}),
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
        ("content", json!("é".repeat(4097))),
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
    engine.finish().await;
}
