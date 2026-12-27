use serde_json::json;

use super::{Device, JSON, Kind, finish, pair, parsed, start, support};

const PROFILE: &str = "/api/bots/profile";
const IMPORT: &str = "/api/bots/import";

#[tokio::test]
async fn only_a_device_can_import() {
    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let (_, node) = pair(&harness, Kind::Node).await;
    let body = r#"{"name":"Finch","memory":"Remember this."}"#;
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

#[tokio::test]
async fn importing_into_a_member_workspace_adds_one_private_bot_with_disabled_skills() {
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
    let request = json!({
        "name":"Finch", "soul":"Write in short sentences.", "memory":"회의는 금요일입니다.",
        "skills":[
            {"title":"Review","summary":"Check work","content":"Read the diff."},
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
        assert_eq!(skill["enabled"], false);
        let doc = member
            .post(PROFILE, &json!({"op":"read","bot_id":bot,"id":skill["id"]}))
            .await;
        assert_eq!(doc["summary"], expected["summary"]);
        assert_eq!(doc["content"], expected["content"]);
    }
    finish(harness).await;
}
