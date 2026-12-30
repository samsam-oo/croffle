use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use super::{Device, JSON, Kind, finish, pair, parsed, start, support};

const PROFILE: &str = "/api/bots/profile";
const IMPORT: &str = "/api/bots/import";
const HISTORY: &str = "/api/chat/history";
const TREE: &str = "/api/chat/tree";
const PNG: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR42mP4z8AAAAMBAQD3A0FDAAAAAElFTkSuQmCC";

#[tokio::test]
async fn only_a_device_can_import() {
    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let (_, node) = pair(&harness, Kind::Node).await;
    let body = r#"{"name":"Finch","chats":[{"title":"Past","messages":[{"role":"user","text":"Remember this.","created_at_ms":0}]}]}"#;
    support::request_with_body(owner.addr, "POST", IMPORT, &[JSON], body)
        .await
        .assert_json(401, r#"{"error":"unauthorized"}"#);
    let auth = format!("Authorization: Bearer {node}");
    support::request_with_body(owner.addr, "POST", IMPORT, &[JSON, &auth], body)
        .await
        .assert_json(403, r#"{"error":"forbidden"}"#);
    assert_eq!(owner.get("/api/bots").await, json!([]));
    finish(harness).await;
}

async fn check_picture(device: &Device, cursor: i64) {
    let response = support::domain::invoke(
        device.addr,
        &device.key,
        croffle_proto::v1::RpcInvoke {
            method: croffle_proto::v1::RpcMethod::ImageDownload as i32,
            target: cursor,
            ..Default::default()
        },
        &[],
    )
    .await;
    assert_eq!(response.status, 200);
    assert_eq!(response.header("content-type"), Some("image/png"));
    assert_eq!(STANDARD.encode(response.bytes), PNG);
}

/// Reassemble a chat from the same exclusive cursors a device uses. In
/// particular, a page boundary need not be a message boundary.
async fn check_history(device: &Device, chat: &Value, expected: &[Value]) {
    let mut after = 0;
    let mut index = 0;
    let mut text = String::new();
    loop {
        let page = device
            .post(HISTORY, &json!({"session_id":chat["id"],"after":after}))
            .await;
        let events = page["events"].as_array().expect("events");
        assert!(!events.is_empty());
        for event in events {
            let cursor = event["cursor"].as_i64().expect("cursor");
            assert!(cursor > after);
            after = cursor;
            assert_eq!(event["session_id"], chat["id"]);
            assert_eq!(event["bot_id"], chat["bot_id"]);
            let original = &expected[index];
            assert_eq!(event["created_at_ms"], original["created_at_ms"]);
            if original["text"] == "/run pwd" {
                assert_eq!(event["kind"], "import_user");
                assert_eq!(event["text"], "/run pwd");
                assert_eq!(event["created_at_ms"], 0);
            }
            text.push_str(event["text"].as_str().expect("message text"));
            let kind = match original["role"].as_str() {
                Some("user") => "import_user",
                Some("assistant") => "import_assistant",
                _ => panic!("unexpected fixture role"),
            };
            if event["kind"] == kind {
                assert_eq!(text, original["text"].as_str().expect("original text"));
                if original.get("images").is_some() {
                    assert_eq!(event["image_count"], 1);
                    check_picture(device, cursor).await;
                } else {
                    assert_eq!(event["image_count"], 0);
                }
                text.clear();
                index += 1;
            } else {
                assert_eq!(event["kind"], format!("{kind}_part"));
                assert_eq!(event["image_count"], 0);
            }
        }
        if !page["more"].as_bool().expect("more") {
            break;
        }
        assert_eq!(events.len(), 40);
    }
    assert_eq!(index, expected.len());
    assert_eq!(chat["last_message"]["cursor"], after);
    assert_eq!(
        chat["last_message"]["created_at_ms"],
        expected[index - 1]["created_at_ms"]
    );
}

#[tokio::test]
async fn a_members_import_keeps_notes_and_each_original_conversation_private() {
    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let member = owner.invite("bob").await;
    // The first part of a long message falls at the end of page one.
    // Timestamps are intentionally out of order and sometimes unknown.
    let mut messages: Vec<_> = (0..39)
        .map(|n| json!({"role":"user","text":format!("기록 {n}\n"),"created_at_ms":100-n}))
        .collect();
    let photo = json!({"mime":"image/png","data":PNG});
    messages.extend([
        json!({"role":"user","text":"a한".repeat(262_144),"created_at_ms":0}),
        json!({"role":"assistant","text":"  답변\n두 줄\r\n".repeat(8192),
               "created_at_ms":1_701_000_000_123_i64,"images":[photo]}),
    ]);
    let request = json!({
        "name":"Finch",
        "notes":[{"title":"2026-01-01 회의","content":"첫째\n둘째\n"}],
        "chats":[
            {"title":"기록","messages":messages},
            {"title":"Commands","messages":[
                {"role":"user","text":"","created_at_ms":1230,"images":[photo]},
                {"role":"assistant","text":"Start here","created_at_ms":1234},
                {"role":"user","text":"/run pwd","created_at_ms":0}
            ]}
        ]
    });
    let created = parsed(member.write(IMPORT, &request).await, 201);
    let roster = member.get("/api/bots").await;
    assert_eq!(roster[0]["session_id"], created["session_id"]);
    let bot = &roster[0]["id"];
    let notes = member
        .post(
            PROFILE,
            &json!({"op":"list","section":"memories","bot_id":bot,"q":"","offset":0,"limit":50}),
        )
        .await;
    assert_eq!(notes["total"], 1);
    let note = member
        .post(
            PROFILE,
            &json!({"op":"read","bot_id":bot,"id":notes["items"][0]["id"]}),
        )
        .await;
    assert_eq!(note["title"], request["notes"][0]["title"]);
    assert_eq!(note["content"], request["notes"][0]["content"]);
    assert_eq!(note["role"], Value::Null);

    let tree = member.get(TREE).await;
    let chats = tree["chats"].as_array().expect("chats");
    assert_eq!(chats.len(), 3);
    let primary = chats
        .iter()
        .find(|chat| chat["id"] == created["session_id"])
        .expect("primary chat");
    assert_eq!(primary["archived"], false);
    assert!(primary["last_message"].is_null());
    for source in request["chats"].as_array().expect("original chats") {
        let chat = chats
            .iter()
            .find(|chat| chat["title"] == source["title"])
            .expect("distinct chat by title");
        assert_ne!(chat["id"], created["session_id"]);
        assert_eq!(chat["bot_id"], *bot);
        assert_eq!(chat["members"], json!([]));
        assert_eq!(chat["archived"], true);
        let restore = json!({"op":"archive","kind":"chat","id":chat["id"],"archived":false});
        assert_eq!(member.post(TREE, &restore).await["id"], chat["id"]);
        check_history(
            &member,
            chat,
            source["messages"].as_array().expect("messages"),
        )
        .await;
        let query = json!({"session_id":chat["id"],"after":0});
        owner.deny(HISTORY, &query).await;
    }
    let restored = member.get(TREE).await;
    let restored = restored["chats"].as_array().expect("restored chats");
    for original in chats {
        let chat = restored
            .iter()
            .find(|chat| chat["id"] == original["id"])
            .expect("same chat after restore");
        assert_eq!(chat["archived"], false);
        assert_eq!(chat["last_message"], original["last_message"]);
    }
    assert_eq!(owner.get(TREE).await["chats"], json!([]));
    let commands = chats
        .iter()
        .find(|chat| chat["title"] == "Commands")
        .expect("commands");
    assert_eq!(commands["last_message"]["text"], "/run");
    finish(harness).await;
}

#[tokio::test]
async fn importing_into_a_member_workspace_adds_one_private_bot_and_its_skills() {
    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let member = owner.invite("bob").await;
    owner.bot("Original").await;
    member.bot("Existing").await;
    let owner_bots = owner.get("/api/bots").await;
    let existing = &member.get("/api/bots").await[0];
    let get = json!({"op":"get","bot_id":existing["id"]});
    let user = &member.post(PROFILE, &get).await["user"];
    member
        .post(
            PROFILE,
            &json!({"op":"edit","bot_id":existing["id"],"id":user["id"],
                    "version":user["version"],"content":"Call me Bob."}),
        )
        .await;
    let before = member.post(PROFILE, &get).await;
    // Exactly 64 KiB each, including the reviewed whitespace and final Korean text.
    let full = |start: &str| {
        let end = "\r\n끝\n";
        format!(
            "{start}{}{end}",
            "x".repeat(64 * 1024 - start.len() - end.len())
        )
    };
    let request = json!({
        "name":"Finch", "soul":full("  성격"), "memory":full("  기억"),
        "skills":[
            {"title":"Review","summary":"Check work","content":full("  검토")},
            {"title":"Plan","summary":"Break down work","content":"List the next steps."}
        ]
    });
    let created = parsed(member.write(IMPORT, &request).await, 201);
    let session = created["session_id"].as_i64().expect("primary chat");
    assert_eq!(created, json!({"session_id":session}));
    let roster = member.get("/api/bots").await;
    let bots = roster.as_array().expect("bots");
    assert_eq!(bots.len(), 2);
    assert!(bots.contains(existing));
    let added = bots
        .iter()
        .find(|bot| bot["session_id"] == session)
        .expect("imported bot owns the returned primary chat");
    assert_eq!(added["name"], "Finch");
    let bot = &added["id"];
    let profile = member
        .post(PROFILE, &json!({"op":"get","bot_id":bot}))
        .await;
    for role in ["soul", "memory"] {
        assert_eq!(profile[role]["content"], request[role]);
    }
    assert_eq!(profile["user"], before["user"]);
    assert_eq!(member.post(PROFILE, &get).await, before);
    assert_eq!(owner.get("/api/bots").await, owner_bots);

    let memories = member
        .post(
            PROFILE,
            &json!({"op":"list","section":"memories","bot_id":bot,"q":"","offset":0,"limit":1}),
        )
        .await;
    assert_eq!(memories["total"], 1);
    assert_eq!(memories["items"][0]["id"], profile["memory"]["id"]);

    let skills = member
        .post(
            PROFILE,
            &json!({"op":"list","section":"skills","bot_id":bot,"q":"","offset":0,"limit":50}),
        )
        .await;
    assert_eq!(skills["total"], 2);
    for expected in request["skills"].as_array().expect("input skills") {
        let skill = skills["items"]
            .as_array()
            .expect("skills")
            .iter()
            .find(|item| item["title"] == expected["title"])
            .expect("skill by title");
        // On from the start, except one too long to be enabled.
        let content = expected["content"].as_str().expect("input content");
        assert_eq!(skill["enabled"], content.len() <= 8 * 1024);
        let doc = member
            .post(PROFILE, &json!({"op":"read","bot_id":bot,"id":skill["id"]}))
            .await;
        assert_eq!(doc["summary"], expected["summary"]);
        assert_eq!(doc["content"], expected["content"]);
    }
    finish(harness).await;
}
