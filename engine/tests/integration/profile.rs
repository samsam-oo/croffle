//! Paired-device bot profiles over the real HTTP router and store.

use std::net::IpAddr;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use croffle_engine::auth::{Auth, Credentials, Kind};
use serde_json::{Value, json};

use crate::support::{Harness, RawResponse, create_bot, request, request_with_body};

const PROFILE: &str = "/api/bots/profile";
// A 3x2 gray JPEG.
const PHOTO: &str = "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAKBueIx4ZKCMgoy0qqC+8P//8Nzc8P//////////////////////////////////////////////////////////wAALCAACAAMBAREA/8QAFAABAAAAAAAAAAAAAAAAAAAAAP/EABQQAQAAAAAAAAAAAAAAAAAAAAD/2gAIAQEAAD8AP//Z";

async fn pair(harness: &Harness, kind: Kind) -> Credentials {
    let auth = Auth::new(harness.pool.clone());
    let token = auth.issue(kind).await.expect("issue token");
    auth.redeem(&token, kind, IpAddr::from([127, 0, 0, 1]))
        .await
        .expect("pair")
}

fn ok(response: RawResponse) -> Value {
    assert_eq!(response.status, 200, "{response:?}");
    response.assert_security_headers();
    serde_json::from_str(&response.body).expect("JSON")
}

async fn post(harness: &Harness, key: &str, body: &str) -> RawResponse {
    request_with_body(
        harness.addr(),
        "POST",
        PROFILE,
        &[
            "Content-Type: application/json",
            &format!("Authorization: Bearer {key}"),
        ],
        body,
    )
    .await
}

async fn roster(harness: &Harness, key: &str) -> Value {
    ok(request(
        harness.addr(),
        "GET",
        "/api/bots",
        &[&format!("Authorization: Bearer {key}")],
    )
    .await)
}

#[tokio::test]
async fn identity_is_one_revision_and_photo_stays_out_of_documents_and_events() {
    let harness = Harness::start().await;
    let key = pair(&harness, Kind::Device).await.key;
    create_bot(harness.addr(), &key, "Robin").await;
    let bot = roster(&harness, &key).await[0]["id"].as_i64().expect("bot");
    let get = json!({"bot_id":bot,"op":"get"}).to_string();
    let first = ok(post(&harness, &key, &get).await);
    let soul = first["soul"]["id"].as_i64().expect("soul");
    assert_eq!(first["soul"]["version"], 1);
    assert_eq!(first["photo"], "");
    assert_eq!(first["look"], "");
    for role in ["soul", "memory", "user"] {
        assert_eq!(first[role]["role"], role);
        assert!(first[role].get("metadata").is_none());
    }
    let bio = "𐐀".repeat(160);
    let mut save = json!({"bot_id":bot,"op":"save","version":1,"name":"  Finch  ","bio":bio,"photo":PHOTO,"soul":"Answer with quiet humor."});
    let saved = ok(post(&harness, &key, &save.to_string()).await);
    assert_eq!(saved, ok(post(&harness, &key, &get).await));
    assert_eq!(saved["name"], "Finch");
    assert_eq!(saved["soul"]["id"], soul);
    assert_eq!(saved["soul"]["summary"], bio);
    assert_eq!(saved["bio"], bio);
    assert_eq!(saved["soul"]["content"], save["soul"]);
    assert_eq!(saved["soul"]["version"], 2);
    assert_eq!(saved["photo"], PHOTO);
    let photo = json!({"bot_id":bot,"op":"photo"}).to_string();
    assert_eq!(
        ok(post(&harness, &key, &photo).await),
        json!({"photo":PHOTO,"look":""})
    );
    save["version"] = json!(2);
    assert_eq!(
        ok(post(&harness, &key, &save.to_string()).await),
        saved,
        "a no-op keeps its revision"
    );
    save["name"] = json!("Wren");
    let renamed = ok(post(&harness, &key, &save.to_string()).await);
    assert_eq!(renamed["soul"]["version"], 3);
    save["photo"] = json!("");
    post(&harness, &key, &save.to_string())
        .await
        .assert_json(409, r#"{"error":"conflict"}"#);
    assert_eq!(
        ok(post(&harness, &key, &photo).await),
        json!({"photo":PHOTO,"look":""})
    );
    save["version"] = json!(3);
    let removed = ok(post(&harness, &key, &save.to_string()).await);
    assert_eq!(removed["soul"]["version"], 4);
    assert_eq!(removed["photo"], "");
    assert_eq!(roster(&harness, &key).await[0]["name"], "Wren");
    let events: Vec<(String, String)> = sqlx::query_as(
        "SELECT kind, text FROM croffle.events WHERE bot_id = $1 AND kind NOT IN ('bot','session') ORDER BY cursor",
    ).bind(bot).fetch_all(&harness.pool).await.expect("change events");
    let changes = [
        ("document_changed".to_owned(), soul.to_string()),
        ("bot_profile_changed".to_owned(), String::new()),
    ];
    assert!(
        events.iter().eq(changes.iter().cycle().take(6)),
        "{events:?}"
    );
    let leaked:bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.document_versions WHERE strpos(snapshot::text, $1) > 0) \
         OR EXISTS (SELECT 1 FROM croffle.documents d WHERE strpos(to_jsonb(d)::text, $1) > 0)",
    ).bind(PHOTO).fetch_one(&harness.pool).await.expect("check snapshots");
    assert!(!leaked);
    harness.finish().await;
}

#[tokio::test]
async fn a_look_versions_the_profile_and_stays_until_a_save_changes_it() {
    const LOOK: &str = "round-glasses beret bow-tie";
    let harness = Harness::start().await;
    let key = pair(&harness, Kind::Device).await.key;
    create_bot(harness.addr(), &key, "Robin").await;
    let bot = roster(&harness, &key).await[0]["id"].as_i64().expect("bot");
    let get = json!({"bot_id":bot,"op":"get"}).to_string();
    let photo = json!({"bot_id":bot,"op":"photo"}).to_string();
    let mut save = json!({"bot_id":bot,"op":"save","version":1,"name":"Robin","bio":"","photo":"","soul":"","look":LOOK});
    let first = ok(post(&harness, &key, &get).await);
    save["bio"] = first["bio"].clone();
    save["soul"] = first["soul"]["content"].clone();

    let dressed = ok(post(&harness, &key, &save.to_string()).await);
    assert_eq!(dressed["look"], LOOK);
    assert_eq!(dressed["soul"]["version"], 2);
    assert_eq!(dressed["soul"]["content"], first["soul"]["content"]);
    assert_eq!(dressed, ok(post(&harness, &key, &get).await));
    assert_eq!(
        ok(post(&harness, &key, &photo).await),
        json!({"photo":"","look":LOOK})
    );
    save["version"] = json!(2);
    assert_eq!(
        ok(post(&harness, &key, &save.to_string()).await),
        dressed,
        "a no-op keeps its revision"
    );

    // An app from before looks does not send the field; null means the same.
    let mut old = save.clone();
    old.as_object_mut().expect("object").remove("look");
    assert_eq!(ok(post(&harness, &key, &old.to_string()).await), dressed);
    old["look"] = Value::Null;
    assert_eq!(ok(post(&harness, &key, &old.to_string()).await), dressed);
    old["photo"] = json!(PHOTO);
    let pictured = ok(post(&harness, &key, &old.to_string()).await);
    assert_eq!(pictured["soul"]["version"], 3);
    assert_eq!(
        ok(post(&harness, &key, &photo).await),
        json!({"photo":PHOTO,"look":LOOK}),
        "a photo keeps the look"
    );

    save["photo"] = json!(PHOTO);
    save["look"] = json!("");
    post(&harness, &key, &save.to_string())
        .await
        .assert_json(409, r#"{"error":"conflict"}"#);
    assert_eq!(ok(post(&harness, &key, &get).await), pictured);
    save["version"] = json!(3);
    let bare = ok(post(&harness, &key, &save.to_string()).await);
    assert_eq!(bare["look"], "");
    assert_eq!(bare["photo"], PHOTO);
    assert_eq!(bare["soul"]["version"], 4);

    let longest = ["a", "b", "c", "d", "e", "f"]
        .map(|c| c.repeat(16))
        .join(" ");
    save["version"] = json!(4);
    save["look"] = json!(longest);
    let longest_saved = ok(post(&harness, &key, &save.to_string()).await);
    assert_eq!(longest_saved["look"], longest);

    let events: Vec<String> = sqlx::query_scalar(
        "SELECT kind FROM croffle.events WHERE bot_id = $1 AND kind NOT IN ('bot','session') ORDER BY cursor",
    ).bind(bot).fetch_all(&harness.pool).await.expect("change events");
    assert_eq!(
        events,
        ["document_changed", "bot_profile_changed"].repeat(4)
    );
    let leaked: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.document_versions WHERE strpos(snapshot::text, $1) > 0) \
         OR EXISTS (SELECT 1 FROM croffle.documents d WHERE strpos(to_jsonb(d)::text, $1) > 0) \
         OR EXISTS (SELECT 1 FROM croffle.events e WHERE strpos(to_jsonb(e)::text, $1) > 0)",
    ).bind("round-glasses").fetch_one(&harness.pool).await.expect("check documents and events");
    assert!(!leaked);
    harness.finish().await;
}

#[tokio::test]
async fn editing_a_legacy_profile_keeps_the_whole_unchanged_summary() {
    let harness = Harness::start().await;
    let key = pair(&harness, Kind::Device).await.key;
    create_bot(harness.addr(), &key, "Robin").await;
    let bot = roster(&harness, &key).await[0]["id"].as_i64().expect("bot");
    let legacy = "한".repeat(170);
    sqlx::query(
        "UPDATE croffle.documents SET summary = $2 WHERE id = \
        (SELECT soul_document_id FROM croffle.bot_contexts WHERE bot_id = $1)",
    )
    .bind(bot)
    .bind(&legacy)
    .execute(&harness.pool)
    .await
    .expect("pre-existing summary");
    let get = json!({"bot_id":bot,"op":"get"}).to_string();
    let current = ok(post(&harness, &key, &get).await);
    assert_eq!(current["bio"], "한".repeat(160));
    let edit = json!({"bot_id":bot,"op":"save","version":1,"name":"New Name",
        "bio":current["bio"],"soul":"","photo":""});
    let saved = ok(post(&harness, &key, &edit.to_string()).await);
    assert_eq!(saved["soul"]["summary"], legacy);
    harness.finish().await;
}

#[tokio::test]
async fn a_device_can_save_full_size_escaped_soul_and_memory_without_changing_user() {
    let harness = Harness::start().await;
    let key = pair(&harness, Kind::Device).await.key;
    create_bot(harness.addr(), &key, "Robin").await;
    let bot = &roster(&harness, &key).await[0]["id"];
    let get = json!({"bot_id":bot,"op":"get"}).to_string();
    let before = ok(post(&harness, &key, &get).await);
    let save = format!(
        r#"{{"bot_id":{bot},"op":"save","version":1,"name":"Robin","bio":"","photo":"","soul":"{}"}}"#,
        r"\u0061".repeat(64 * 1024)
    );
    let saved = ok(post(&harness, &key, &save).await);
    assert_eq!(saved["soul"]["content"], "a".repeat(64 * 1024));

    let edit = |role: &str, content: &str| {
        let doc = &before[role];
        json!({"op":"edit","bot_id":bot,"id":doc["id"],"version":doc["version"],"content":content})
            .to_string()
    };
    for (role, limit) in [("memory", 64 * 1024), ("user", 8 * 1024)] {
        post(&harness, &key, &edit(role, &"x".repeat(limit + 1)))
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
    }
    let memory = "\\".repeat(64 * 1024);
    let edited = ok(post(&harness, &key, &edit("memory", &memory)).await);
    assert_eq!(edited["content"], memory);
    let after = ok(post(&harness, &key, &get).await);
    assert_eq!(after["memory"], edited);
    assert_eq!(after["soul"], saved["soul"]);
    assert_eq!(after["user"], before["user"]);
    harness.finish().await;
}

#[tokio::test]
async fn malformed_or_unauthorized_profiles_do_not_change_identity() {
    let harness = Harness::start().await;
    let device = pair(&harness, Kind::Device).await;
    let key = &device.key;
    create_bot(harness.addr(), key, "Robin").await;
    let bot = roster(&harness, key).await[0]["id"].as_i64().expect("bot");
    let get = json!({"bot_id":bot,"op":"get"}).to_string();
    let before = ok(post(&harness, key, &get).await);
    let save = json!({"bot_id":bot,"op":"save","version":1,"name":"Finch","bio":"Hello","photo":"","soul":"Speak plainly."});
    for (field, value) in [
        ("name", "  ".to_owned()),
        ("name", "new\nname".to_owned()),
        ("name", "a".repeat(65)),
        ("bio", "a".repeat(161)),
        ("soul", "a".repeat(64 * 1024 + 1)),
        (
            "soul",
            "ghp_0123456789abcdefghijABCDEFGHIJ012345".to_owned(),
        ),
        ("photo", format!("data:image/jpeg;base64,{PHOTO}")),
        ("photo", STANDARD.encode([0xff, 0xd8, 0xff, 0xd9])),
        ("photo", STANDARD.encode(vec![0; 32 * 1024 + 1])),
        ("look", "Beret".to_owned()),
        ("look", "beret2".to_owned()),
        ("look", "-beret".to_owned()),
        ("look", " beret".to_owned()),
        ("look", "beret ".to_owned()),
        ("look", "beret  scarf".to_owned()),
        ("look", "beret\nscarf".to_owned()),
        ("look", "beret scarf beret".to_owned()),
        ("look", "a b c d e a".to_owned()),
        ("look", "a b c d e f g".to_owned()),
        ("look", "a".repeat(17)),
        ("metadata", "extra".to_owned()),
    ] {
        let mut invalid = save.clone();
        invalid[field] = json!(value);
        post(&harness, key, &invalid.to_string())
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
    }
    let duplicate = format!(r#"{{"op":"get","bot_id":{bot},"bot_id":{bot}}}"#);
    post(&harness, key, &duplicate)
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);
    assert_eq!(ok(post(&harness, key, &get).await), before);
    let node = pair(&harness, Kind::Node).await;
    assert_eq!(post(&harness, &node.key, &get).await.status, 403);
    Auth::new(harness.pool.clone())
        .revoke(device.id)
        .await
        .expect("revoke");
    assert_eq!(post(&harness, key, &save.to_string()).await.status, 401);
    harness.finish().await;
}
