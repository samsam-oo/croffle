//! Both fake vendor CLIs receive answer bytes, never the card's gallery bytes.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use super::*;

const RED: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR42mP4z8AAAAMBAQD3A0FDAAAAAElFTkSuQmCC";
const GREEN: &str = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAIAAAB7QOjdAAAADUlEQVR42mNg+M8ARAAHAAH/v/VSwQAAAABJRU5ErkJggg==";
const JPEG: &str = "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAKBueIx4ZKCMgoy0qqC+8P//8Nzc8P//////////////////////////////////////////////////////////2wBDAaq0tPDS8P//////////////////////////////////////////////////////////////////////////////wAARCAACAAMDAREAAhEBAxEB/8QAFAABAAAAAAAAAAAAAAAAAAAAAv/EABQQAQAAAAAAAAAAAAAAAAAAAAD/xAAVAQEBAAAAAAAAAAAAAAAAAAABA//EABQRAQAAAAAAAAAAAAAAAAAAAAD/2gAMAwEAAhEDEQA/ACFH/9k=";
const PHOTOS: [(&str, &str); 3] = [
    ("image/png", GREEN),
    ("image/jpeg", JPEG),
    ("image/png", RED),
];

fn actions() -> Vec<String> {
    vec![
        format!(
            "/images {}",
            json!({ "images": [format!("data:image/png;base64,{RED}")], "caption": "Reference only" })
        ),
        format!(
            "/ask {}",
            json!({ "title": "Show the result", "questions": [
            { "id": "z", "type": "photo", "title": "Before", "images": [{ "image": 0 }] },
            { "id": "a", "type": "photo", "title": "After" },
            { "id": "skipped", "type": "photo", "title": "Optional", "required": false },
            { "id": "delegated", "type": "photo", "title": "Decide", "allow_delegate": true },
        ] })
        ),
    ]
}

async fn photo_card(env: &Env, after: i64) -> Value {
    let requested = env.wait_for(after, "ask_requested").await;
    let response = request(env.addr(), "GET", ASKING, &[&env.bearer()]).await;
    assert_eq!(response.status, 200, "{response:?}");
    let snapshot: Value = serde_json::from_str(&response.body).expect("snapshot");
    assert_eq!(snapshot["requests"], json!([]));
    let photo = snapshot["photo_requests"]
        .as_array()
        .expect("photo requests");
    assert_eq!(photo.len(), 1, "{snapshot}");
    assert_eq!(photo[0]["request_id"], requested.text);
    photo[0].clone()
}

async fn upload(env: &Env) -> Vec<String> {
    let mut ids = Vec::new();
    for (mime, encoded) in PHOTOS {
        let bytes = STANDARD.decode(encoded).expect("picture fixture");
        let response = crate::support::domain::invoke(
            env.addr(),
            &env.key,
            v1::RpcInvoke {
                method: v1::RpcMethod::ImageUpload.into(),
                mime: mime.to_owned(),
                size: u32::try_from(bytes.len()).expect("size"),
                ..Default::default()
            },
            &bytes,
        )
        .await;
        assert!([200, 201].contains(&response.status), "{response:?}");
        let response: Value = serde_json::from_str(&response.body).expect("upload");
        ids.push(response["id"].as_str().expect("upload id").to_owned());
    }
    ids
}

fn answer(card: &Value, ids: &[String]) -> Value {
    json!({ "request_id": card["request_id"], "status": "answered", "answers": {
        "a": { "state": "answered", "image_ids": [ids[2]] },
        "z": { "state": "answered", "image_ids": [ids[0], ids[1]] },
        "skipped": { "state": "skipped" }, "delegated": { "state": "delegated" },
    } })
}

fn normalized(card: &Value) -> Value {
    json!({ "request_id": card["request_id"], "status": "answered", "answers": {
        "z": { "state": "answered", "image_start": 0, "image_count": 2 },
        "a": { "state": "answered", "image_start": 2, "image_count": 1 },
        "skipped": { "state": "skipped" }, "delegated": { "state": "delegated" },
    } })
}

fn urls() -> Vec<String> {
    PHOTOS
        .iter()
        .map(|(mime, data)| format!("data:{mime};base64,{data}"))
        .collect()
}

/// Only image content blocks count as delivery; matching prose or a count
/// without the actual bytes cannot satisfy this assertion.
fn tool_photos(env: &Env, provider: &str) -> Vec<Vec<String>> {
    env.fakes
        .lines(&format!("tool-{provider}-alpha"))
        .iter()
        .map(|line| {
            let reply: Value = serde_json::from_str(line).expect("tool response");
            let content = if provider == "codex" {
                &reply["result"]["contentItems"]
            } else {
                &reply["response"]["response"]["mcp_response"]["result"]["content"]
            };
            content
                .as_array()
                .expect("content blocks")
                .iter()
                .skip(1)
                .map(|block| {
                    if provider == "codex" {
                        assert_eq!(block["type"], "inputImage");
                        block["imageUrl"].as_str().expect("data URL").to_owned()
                    } else {
                        assert_eq!(block["type"], "image");
                        format!(
                            "data:{};base64,{}",
                            block["mimeType"].as_str().expect("media type"),
                            block["data"].as_str().expect("picture bytes")
                        )
                    }
                })
                .collect()
        })
        .collect()
}

/// The last provider turn, including late-answer attachments rather than
/// tool replies. Both vendor shapes are checked as their public protocols.
pub(super) fn input(env: &Env, provider: &str) -> (Vec<String>, String) {
    let line: Value =
        serde_json::from_str(env.fakes.record(&format!("turn-{provider}-alpha")).trim())
            .expect("turn input");
    let parts = if provider == "codex" {
        &line["params"]["input"]
    } else {
        &line["message"]["content"]
    };
    if let Some(text) = parts.as_str() {
        return (Vec::new(), text.to_owned());
    }
    let (mut photos, mut text) = (Vec::new(), String::new());
    for part in parts.as_array().expect("input blocks") {
        match part["type"].as_str() {
            Some("text") => text.push_str(part["text"].as_str().expect("text")),
            Some("image") if provider == "codex" => {
                photos.push(part["url"].as_str().expect("image URL").to_owned())
            }
            Some("image") => {
                let source = &part["source"];
                assert_eq!(source["type"], "base64");
                photos.push(format!(
                    "data:{};base64,{}",
                    source["media_type"].as_str().expect("media type"),
                    source["data"].as_str().expect("base64")
                ));
            }
            other => panic!("unexpected provider input {other:?}: {part}"),
        }
    }
    (photos, text)
}

async fn assert_cleaned(env: &Env, card: &Value, ids: &[String]) {
    let answers: Option<String> =
        sqlx::query_scalar("SELECT answers FROM croffle.asking WHERE request_id = $1")
            .bind(card["request_id"].as_str())
            .fetch_one(&env.pool)
            .await
            .expect("answer cleanup");
    assert_eq!(answers, None);
    let rows: Vec<String> =
        sqlx::query_scalar("SELECT e::text FROM croffle.events e ORDER BY cursor")
            .fetch_all(&env.pool)
            .await
            .expect("event records");
    for row in rows {
        assert!(!row.contains("base64"), "{row}");
        assert!(!row.contains("image_ids"), "{row}");
        for id in ids {
            assert!(!row.contains(id), "upload ID in {row}");
        }
    }
}

async fn inline(provider: &str) {
    let env = env_on(provider).await;
    env.fakes.plan(provider, TOKEN_A, "tools");
    env.fakes.actions(&actions());
    let ids = upload(&env).await;
    let before = env.events.latest().await.expect("cursor");
    let task = env.spawn("Compare the reference with my photos");
    let card = photo_card(&env, before).await;
    let body = answer(&card, &ids);
    take(&env, &body).await;
    done(task).await.expect("inline turn completed");
    let told = results(&env, provider);
    assert_eq!(told.len(), 2);
    assert_eq!(
        serde_json::from_str::<Value>(&told[1]).expect("answer"),
        normalized(&card)
    );
    assert_eq!(
        tool_photos(&env, provider),
        vec![Vec::<String>::new(), urls()]
    );
    let turn = Turn::after(&env.events, before, env.session).await;
    turn.assert_reply("tools done");
    assert_eq!(turn.texts("user"), ["Compare the reference with my photos"]);
    assert_eq!(closed(&turn.events), [json!("answered")]);
    let resolution = turn
        .events
        .iter()
        .find(|event| event.kind == "ask_resolved")
        .expect("resolution");
    let record: Value = serde_json::from_str(&resolution.text).expect("record");
    assert_eq!(record["image_count"], 3);
    assert_cleaned(&env, &card, &ids).await;
    take(&env, &body).await;
    assert_eq!(
        chat::schedule::pass(&env.chat, &Channels::default()).await,
        Ok(0)
    );
    env.fakes.plan(provider, TOKEN_A, "reply");
    env.say("Continue without another photo answer").await;
    assert!(
        input(&env, provider).0.is_empty(),
        "the next ordinary turn gets no answer photos"
    );
    assert_eq!(
        tool_photos(&env, provider),
        vec![Vec::<String>::new(), urls()]
    );
    env.finish(&ids.iter().map(String::as_str).collect::<Vec<_>>())
        .await;
}

async fn late(provider: &str, hidden: bool) {
    let mut env = env_on(provider).await;
    if hidden {
        env.session = sqlx::query_scalar(
            "INSERT INTO croffle.sessions (bot_id, is_primary, title) \
             VALUES ($1, false, 'Late photo work') RETURNING id",
        )
        .bind(env.bot)
        .fetch_one(&env.pool)
        .await
        .expect("secondary session");
    }
    env.fakes.plan(provider, TOKEN_A, "tools");
    env.fakes.actions(&actions());
    let before = env.events.latest().await.expect("cursor");
    let task = env.spawn("Compare the reference when I return");
    let card = photo_card(&env, before).await;
    sqlx::query(
        "UPDATE croffle.asking SET created_at = now() - interval '2 days' WHERE request_id = $1",
    )
    .bind(card["request_id"].as_str())
    .execute(&env.pool)
    .await
    .expect("release inline wait");
    done(task).await.expect("pending turn ended");
    let told = results(&env, provider);
    assert_eq!(told.len(), 2);
    assert_eq!(
        serde_json::from_str::<Value>(&told[1]).expect("pending")["status"],
        "pending"
    );
    assert_eq!(
        tool_photos(&env, provider),
        vec![Vec::<String>::new(), Vec::new()]
    );
    if hidden {
        // A channel-only session must be secondary and have no members.
        // Hide after the original turn ends, before accepting its late answer.
        sqlx::query("UPDATE croffle.sessions SET channel_only = true WHERE id = $1")
            .bind(env.session)
            .execute(&env.pool)
            .await
            .expect("hide secondary session");
        let shown = photo_card(&env, before).await;
        assert_eq!(
            shown["session_id"], "0",
            "the card does not expose its chat"
        );
    }
    let ids = upload(&env).await;
    let body = answer(&card, &ids);
    take(&env, &body).await;
    take(&env, &body).await;
    chat::recover(&env.pool)
        .await
        .expect("restart before delivery");
    env.fakes.plan(provider, TOKEN_A, "reply");
    let before = env.events.latest().await.expect("resolution cursor");
    let channels = Channels::default();
    let (first, second) = tokio::join!(
        chat::schedule::pass(&env.chat, &channels),
        chat::schedule::pass(&env.chat, &channels)
    );
    assert_eq!(first.expect("pass") + second.expect("competing pass"), 1);
    let next = Turn::after(&env.events, before, env.session).await;
    assert_eq!(next.texts("ai_started").len(), 1);
    assert!(next.texts("user").is_empty());
    assert!(next.texts("ask_requested").is_empty());
    assert!(
        next.texts("assistant_images").is_empty(),
        "the old gallery is never replayed"
    );
    let (photos, text) = input(&env, provider);
    assert_eq!(
        photos,
        urls(),
        "only answer photos, in prompt and per-answer order"
    );
    let answer_line = text
        .lines()
        .find_map(|line| {
            serde_json::from_str::<Value>(line)
                .ok()
                .filter(|value| value["request_id"] == card["request_id"])
        })
        .expect("normalized continuation answer");
    assert_eq!(answer_line, normalized(&card));
    if hidden {
        assert!(
            text.contains("This is an owner-only continuation, not a new incoming message."),
            "hidden answers must not become a reply to the channel"
        );
        let still_hidden: bool =
            sqlx::query_scalar("SELECT channel_only FROM croffle.sessions WHERE id = $1")
                .bind(env.session)
                .fetch_one(&env.pool)
                .await
                .expect("session visibility");
        assert!(still_hidden, "answering does not expose the hidden session");
    }
    for id in &ids {
        assert!(!text.contains(id), "upload ID in provider prompt");
    }
    assert_eq!(
        tool_photos(&env, provider),
        vec![Vec::<String>::new(), Vec::new()],
        "late photos are not also replayed as a tool result"
    );
    assert_cleaned(&env, &card, &ids).await;
    take(&env, &body).await;
    chat::recover(&env.pool)
        .await
        .expect("restart after delivery");
    assert_eq!(chat::schedule::pass(&env.chat, &channels).await, Ok(0));
    if !hidden {
        env.say("Carry on without repeating the answer").await;
        assert!(input(&env, provider).0.is_empty());
    }
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.events WHERE kind = 'ask_resolved' AND strpos(text, $1) > 0",
    )
    .bind(card["request_id"].as_str())
    .fetch_one(&env.pool)
    .await
    .expect("resolution count");
    assert_eq!(count, 1);
    env.finish(&ids.iter().map(String::as_str).collect::<Vec<_>>())
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_receives_ordered_inline_photo_answers_once() {
    inline("codex").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn claude_receives_ordered_inline_photo_answers_once() {
    inline("claude").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_receives_ordered_late_photo_answers_once() {
    late("codex", false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn claude_receives_ordered_late_photo_answers_once() {
    late("claude", false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_receives_late_photo_answers_in_a_hidden_session() {
    late("codex", true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn claude_receives_late_photo_answers_in_a_hidden_session() {
    late("claude", true).await;
}
