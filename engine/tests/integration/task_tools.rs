//! `/task` calls of an AI turn: tasks live as the bot's documents with
//! task metadata, writes keep the rest of a document and refuse stale
//! versions, and documents that are no task of the bot, SOUL and MEMORY
//! included, are never read or changed as tasks.

use croffle_engine::Fault;
use serde_json::{Value, json};

use super::Setup;

/// Runs `/task <request>` and parses its answer.
async fn task(setup: &Setup, request: Value) -> Result<Value, Fault> {
    let answer = setup.execute(&format!("/task {request}")).await?;
    Ok(serde_json::from_str(&answer).expect("task answer is JSON"))
}

/// The stored version and metadata of document `id`.
async fn stored(setup: &Setup, id: i64) -> (i64, Value) {
    sqlx::query_as("SELECT version, metadata FROM croffle.documents WHERE id = $1")
        .bind(id)
        .fetch_one(setup.pool())
        .await
        .expect("read document")
}

/// Adds a document of `bot` with `metadata` directly, as a user's own
/// write would have.
async fn insert(setup: &Setup, bot: i64, title: &str, metadata: Value) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO croffle.documents (bot_id, title, metadata) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(bot)
    .bind(title)
    .bind(metadata)
    .fetch_one(setup.pool())
    .await
    .expect("add document")
}

fn field(value: &Value, name: &str) -> i64 {
    value[name].as_i64().expect("integer field")
}

/// The titles of a `list` answer, in order.
fn titles(answer: &Value) -> Vec<&str> {
    answer["tasks"]
        .as_array()
        .expect("tasks")
        .iter()
        .map(|task| task["title"].as_str().expect("title"))
        .collect()
}

#[tokio::test]
async fn tasks_go_through_their_lifecycle_as_documents() {
    let setup = Setup::start().await;

    let docs = task(
        &setup,
        json!({"op": "create", "title": "  Ship docs ", "content": "draft"}),
    )
    .await
    .expect("create task");
    assert_eq!(
        (
            &docs["title"],
            &docs["state"],
            &docs["priority"],
            &docs["content"]
        ),
        (
            &json!("Ship docs"),
            &json!("pending"),
            &json!("normal"),
            &json!("draft")
        )
    );
    let id = field(&docs, "id");
    let first = field(&docs, "version");
    let bug = task(
        &setup,
        json!({"op": "create", "title": "Fix bug", "priority": "high"}),
    )
    .await
    .expect("create task");
    assert_eq!(
        (&bug["content"], &bug["state"]),
        (&json!(""), &json!("pending"))
    );

    let all = task(&setup, json!({"op": "list"})).await.expect("list");
    assert_eq!(titles(&all), ["Fix bug", "Ship docs"]);
    assert_eq!(all["next"], Value::Null);
    let page = task(&setup, json!({"op": "list", "limit": 1}))
        .await
        .expect("list");
    assert_eq!((titles(&page), &page["next"]), (vec!["Fix bug"], &json!(1)));
    let page = task(&setup, json!({"op": "list", "limit": 1, "offset": 1}))
        .await
        .expect("list");
    assert_eq!(
        (titles(&page), &page["next"]),
        (vec!["Ship docs"], &Value::Null)
    );

    let started = task(
        &setup,
        json!({"op": "update", "id": id, "version": first, "state": "in_progress",
               "title": "Ship the docs"}),
    )
    .await
    .expect("update task");
    assert_eq!(field(&started, "version"), first + 1);
    assert_eq!(
        (&started["title"], &started["state"], &started["content"]),
        (
            &json!("Ship the docs"),
            &json!("in_progress"),
            &json!("draft")
        )
    );
    let read = task(&setup, json!({"op": "read", "id": id}))
        .await
        .expect("read");
    assert_eq!(read["state"], "in_progress");
    assert!(read["created_at"].is_string() && read["updated_at"].is_string());

    // The user annotates the document meanwhile; the agent's copy is stale.
    sqlx::query(
        "UPDATE croffle.documents SET metadata = metadata || '{\"owner\": \"me\"}', \
         version = version + 1 WHERE id = $1",
    )
    .bind(id)
    .execute(setup.pool())
    .await
    .expect("user edit");
    let annotated = first + 2;
    let stale = json!({"op": "complete", "id": id, "version": first + 1});
    assert_eq!(task(&setup, stale).await, Err(Fault::Conflict));
    let stale = json!({"op": "update", "id": id, "version": first, "priority": "low"});
    assert_eq!(task(&setup, stale).await, Err(Fault::Conflict));
    assert_eq!(
        stored(&setup, id).await,
        (
            annotated,
            json!({"kind": "task", "state": "in_progress", "priority": "normal", "owner": "me"})
        )
    );

    let done = task(
        &setup,
        json!({"op": "complete", "id": id, "version": annotated}),
    )
    .await
    .expect("complete task");
    assert_eq!(
        (&done["state"], field(&done, "version")),
        (&json!("done"), annotated + 1)
    );
    assert_eq!(
        stored(&setup, id).await.1,
        json!({"kind": "task", "state": "done", "priority": "normal", "owner": "me"})
    );
    // The document stays an ordinary active document of the bot.
    let document: Value = serde_json::from_str(
        &setup
            .execute(&format!("/doc {}", json!({"op": "read", "id": id})))
            .await
            .expect("read document"),
    )
    .expect("document answer");
    assert_eq!(
        (&document["status"], &document["title"]),
        (&json!("active"), &json!("Ship the docs"))
    );

    let all = task(&setup, json!({"op": "list"})).await.expect("list");
    assert_eq!(
        titles(&all),
        ["Fix bug", "Ship the docs"],
        "open tasks first"
    );
    let done = task(&setup, json!({"op": "list", "state": "done"}))
        .await
        .expect("list");
    assert_eq!(titles(&done), ["Ship the docs"]);
    let high = task(&setup, json!({"op": "list", "priority": "high"}))
        .await
        .expect("list");
    assert_eq!(titles(&high), ["Fix bug"]);

    let reopened = task(
        &setup,
        json!({"op": "update", "id": id, "version": annotated + 1, "state": "pending",
               "priority": "low"}),
    )
    .await
    .expect("reopen task");
    assert_eq!(
        (&reopened["state"], &reopened["priority"]),
        (&json!("pending"), &json!("low"))
    );

    // Long content is read 16 KiB at a time.
    let long = task(
        &setup,
        json!({"op": "create", "title": "Long", "content": "a".repeat(20_000)}),
    )
    .await
    .expect("create long task");
    assert_eq!(
        (&long["content_bytes"], &long["content_next"]),
        (&json!(20_000), &json!(16_384))
    );
    let rest = task(
        &setup,
        json!({"op": "read", "id": field(&long, "id"), "content_offset": 16_384}),
    )
    .await
    .expect("read rest");
    assert_eq!(rest["content"], "a".repeat(20_000 - 16_384));
    assert_eq!(rest["content_next"], Value::Null);
    setup.harness.finish().await;
}

#[tokio::test]
async fn only_tasks_of_the_bot_are_tasks() {
    let setup = Setup::start().await;
    let (soul, memory): (i64, i64) = sqlx::query_as(
        "SELECT soul_document_id, memory_document_id FROM croffle.bot_contexts WHERE bot_id = $1",
    )
    .bind(setup.bot)
    .fetch_one(setup.pool())
    .await
    .expect("read context");
    let spoofed = json!({"kind": "task", "state": "pending", "priority": "high"});
    for id in [soul, memory] {
        sqlx::query("UPDATE croffle.documents SET metadata = $2 WHERE id = $1")
            .bind(id)
            .bind(&spoofed)
            .execute(setup.pool())
            .await
            .expect("spoof role");
    }
    let other: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.bots (name, created_by) VALUES ('other', $1) RETURNING id",
    )
    .bind(setup.device.id)
    .fetch_one(setup.pool())
    .await
    .expect("add bot");
    let foreign = insert(&setup, other, "Foreign", spoofed.clone()).await;
    let plain = insert(&setup, setup.bot, "Notes", json!({"kind": "note"})).await;
    let blocked = insert(
        &setup,
        setup.bot,
        "Blocked",
        json!({"kind": "task", "state": "blocked", "priority": "high"}),
    )
    .await;
    let archived = insert(&setup, setup.bot, "Archived", spoofed.clone()).await;
    sqlx::query("UPDATE croffle.documents SET status = 'archived' WHERE id = $1")
        .bind(archived)
        .execute(setup.pool())
        .await
        .expect("archive task");
    let mine = insert(&setup, setup.bot, "Mine", spoofed.clone()).await;

    let all = task(&setup, json!({"op": "list"})).await.expect("list");
    assert_eq!(titles(&all), ["Mine"]);
    for id in [soul, memory, foreign, plain, blocked, archived, i64::MAX] {
        let before: Option<(i64, Value)> =
            sqlx::query_as("SELECT version, metadata FROM croffle.documents WHERE id = $1")
                .bind(id)
                .fetch_optional(setup.pool())
                .await
                .expect("read document");
        assert_eq!(
            task(&setup, json!({"op": "read", "id": id})).await,
            Err(Fault::Invalid)
        );
        let update = json!({"op": "update", "id": id, "version": 1, "title": "Taken"});
        assert_eq!(task(&setup, update).await, Err(Fault::Invalid));
        let complete = json!({"op": "complete", "id": id, "version": 1});
        assert_eq!(task(&setup, complete).await, Err(Fault::Invalid));
        if let Some(before) = before {
            assert_eq!(stored(&setup, id).await, before, "document {id} unchanged");
        }
    }

    let read = task(&setup, json!({"op": "read", "id": mine}))
        .await
        .expect("read");
    assert_eq!(
        (&read["title"], &read["priority"]),
        (&json!("Mine"), &json!("high"))
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn escaped_content_is_paged_within_an_answer() {
    let setup = Setup::start().await;
    // 8000 stored bytes that JSON writes as 40000: one byte-counted page
    // would not fit in an answer.
    let content = format!("{}{}", "\"".repeat(2_000), "\u{1}".repeat(6_000));
    let request = json!({"op": "create", "title": "\"".repeat(180), "content": &content});
    let mut text = setup
        .execute(&format!("/task {request}"))
        .await
        .expect("create task");
    let mut read = String::new();
    let mut pages = 0;
    loop {
        assert!(text.len() <= 32 * 1024, "answer of {} bytes", text.len());
        let answer: Value = serde_json::from_str(&text).expect("task answer is JSON");
        assert_eq!(answer["content_bytes"], json!(content.len()));
        read.push_str(answer["content"].as_str().expect("content"));
        pages += 1;
        let Some(next) = answer["content_next"].as_u64() else {
            break;
        };
        let request = json!({"op": "read", "id": field(&answer, "id"), "content_offset": next});
        text = setup
            .execute(&format!("/task {request}"))
            .await
            .expect("read task");
    }
    assert_eq!(read, content);
    assert!(pages > 2, "{pages} pages");
    setup.harness.finish().await;
}

#[tokio::test]
async fn malformed_task_requests_change_nothing() {
    let setup = Setup::start().await;
    let created = task(&setup, json!({"op": "create", "title": "Real"}))
        .await
        .expect("create task");
    let (id, version) = (field(&created, "id"), field(&created, "version"));
    let refused = [
        json!({"op": "create"}),
        json!({"op": "create", "title": "  "}),
        json!({"op": "create", "title": "x".repeat(181)}),
        json!({"op": "create", "title": "A", "priority": "urgent"}),
        json!({"op": "create", "title": "A", "state": "done"}),
        json!({"op": "create", "title": "A", "content": "a".repeat(64 * 1024 + 1)}),
        json!({"op": "create", "title": "A", "metadata": {"kind": "task"}}),
        json!({"op": "create", "title": "A", "bot_id": 1}),
        json!({"op": "delete", "id": id}),
        json!({"op": "list", "state": "blocked"}),
        json!({"op": "list", "priority": "HIGH"}),
        json!({"op": "list", "limit": 0}),
        json!({"op": "list", "limit": 31}),
        json!({"op": "list", "offset": -1}),
        json!({"op": "list", "query": "Real"}),
        json!({"op": "read", "id": "1"}),
        json!({"op": "read", "id": id, "content_offset": -1}),
        json!({"op": "read", "id": id, "content_offset": 1000}),
        json!({"op": "update", "id": id, "version": version}),
        json!({"op": "update", "id": id, "version": version, "state": "finished"}),
        json!({"op": "update", "id": id, "version": version, "priority": "urgent"}),
        json!({"op": "update", "id": id, "version": version, "title": ""}),
        json!({"op": "update", "id": id, "version": version, "status": "archived"}),
        json!({"op": "update", "id": id, "title": "B"}),
        json!({"op": "complete", "id": id}),
        json!({"op": "complete", "id": id, "version": version, "state": "pending"}),
    ];
    for request in refused {
        assert_eq!(
            task(&setup, request.clone()).await,
            Err(Fault::Invalid),
            "{request} is refused"
        );
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.documents WHERE bot_id = $1")
        .bind(setup.bot)
        .fetch_one(setup.pool())
        .await
        .expect("count documents");
    assert_eq!(count, 3, "SOUL, MEMORY, and the one task");
    assert_eq!(
        stored(&setup, id).await,
        (
            version,
            json!({"kind": "task", "state": "pending", "priority": "normal"})
        )
    );
    setup.harness.finish().await;
}
