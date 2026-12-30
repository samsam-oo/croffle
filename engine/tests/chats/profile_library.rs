//! The profile is a bounded view, not a second document store or an
//! alternative way to edit the bot's identity, tasks or enabled skills.

use croffle_engine::auth::Kind;
use serde_json::{Value, json};

use crate::support::mcp::{bot, pair};
use crate::support::{self, Harness, RawResponse};

const PROFILE: &str = "/api/bots/profile";
const DOCUMENTS: &str = "/api/documents";

struct Library {
    harness: Harness,
    bearer: String,
    device: i64,
    bot: i64,
}

impl Library {
    async fn start() -> Self {
        let harness = Harness::start().await;
        let (device, key) = pair(&harness, Kind::Device).await;
        let bot = bot(&harness.pool, device, "Librarian").await;
        Self {
            harness,
            bearer: format!("Authorization: Bearer {key}"),
            device,
            bot,
        }
    }

    async fn call(&self, path: &str, mut request: Value) -> RawResponse {
        if request.get("bot_id").is_none() {
            request["bot_id"] = self.bot.into();
        }
        support::request_with_body(
            self.harness.addr(),
            "POST",
            path,
            &["Content-Type: application/json", &self.bearer],
            &request.to_string(),
        )
        .await
    }

    async fn ok(&self, path: &str, request: Value) -> Value {
        let response = self.call(path, request).await;
        assert_eq!(response.status, 200, "{response:?}");
        serde_json::from_str(&response.body).expect("JSON")
    }

    async fn invalid(&self, request: Value) {
        self.call(PROFILE, request)
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
    }

    async fn create(&self, mut fields: Value) -> i64 {
        fields["op"] = json!("create");
        self.ok(DOCUMENTS, fields).await["id"]
            .as_i64()
            .expect("document id")
    }

    async fn listed(&self, section: &str, q: &str) -> Value {
        self.ok(
            PROFILE,
            json!({"op":"list","section":section,"q":q,"offset":0,"limit":50}),
        )
        .await
    }
}

#[tokio::test]
async fn visibility_precedes_search_paging_and_graph_expansion() {
    let lib = Library::start().await;
    let other = bot(&lib.harness.pool, lib.device, "Other").await;
    let foreign = lib
        .create(json!({"bot_id":other,"title":"Elsewhere","content":"회의록"}))
        .await;
    let context = lib.ok(DOCUMENTS, json!({"op":"context"})).await;
    let soul = context["soul"]["id"].as_i64().expect("SOUL");
    let memory = context["memory"]["id"].as_i64().expect("MEMORY");
    let task = lib
        .create(json!({"title":"Work","content":"회의록","metadata":{"kind":"task"}}))
        .await;
    let archive = lib.create(json!({"title":"Internal","content":"회의록","metadata":{"kind":"archive","learned":true}})).await;
    let archived = lib
        .create(json!({"title":"Old","content":"회의록","status":"archived"}))
        .await;
    let skill = lib.create(json!({"title":"Procedure","content":"회의록","metadata":{"kind":"skill","enabled":true}})).await;
    let first = lib
        .create(
            json!({"title":"First","content":"회의록","metadata":{"score":1.25},
        "links":[memory,task,soul,archive,archived,skill]}),
        )
        .await;
    let second = lib
        .create(json!({"title":"Next","content":"different","links":[first]}))
        .await;
    let found = lib.listed("memories", "회의를").await;
    assert_eq!(found["total"], 1);
    let hit = &found["items"][0];
    assert_eq!(hit["id"], first);
    assert_eq!(
        hit["links"],
        json!([second]),
        "real backlink outside search page"
    );
    assert!(hit.get("metadata").is_none());
    assert!(hit.get("score").is_none());
    assert_eq!(lib.listed("skills", "").await["items"][0]["enabled"], false);
    let next = lib
        .ok(
            PROFILE,
            json!({"op":"list","section":"memories","q":"","offset":0,"limit":1,"linked_to":first}),
        )
        .await;
    assert_eq!(next["total"], 1);
    assert_eq!(next["items"][0]["id"], second);
    assert_eq!(next["items"][0]["links"], json!([first]));
    let past = lib
        .ok(
            PROFILE,
            json!({"op":"list","section":"memories","q":"","offset":2,"limit":1}),
        )
        .await;
    assert_eq!(past, json!({"total":2,"items":[]}));
    let doc = lib.ok(PROFILE, json!({"op":"read","id":first})).await;
    assert_eq!(doc["links"], json!([skill]));
    assert_eq!(doc["backlinks"], json!([second]));
    assert_eq!(
        doc["related"],
        json!([{"id":skill,"title":"Procedure"},{"id":second,"title":"Next"}])
    );
    assert!(doc.get("metadata").is_none());
    assert_eq!(
        lib.ok(PROFILE, json!({"op":"read","id":skill})).await["skill"],
        true
    );
    for id in [foreign, soul, task, archive, archived] {
        lib.invalid(json!({"op":"read","id":id})).await;
        lib.invalid(json!({"op":"history","id":id,"limit":10,"offset":0}))
            .await;
        lib.invalid(json!({"op":"sources","id":id})).await;
        lib.invalid(
            json!({"op":"list","section":"memories","q":"","offset":0,"limit":10,"linked_to":id}),
        )
        .await;
    }
    for id in [foreign, soul, task, archive, archived, skill] {
        lib.invalid(json!({"op":"edit","id":id,"version":1,"content":"replacement"}))
            .await;
        lib.invalid(json!({"op":"forget","id":id,"version":1}))
            .await;
    }
    // Context roles cannot be forged or hidden through metadata.
    lib.ok(
        DOCUMENTS,
        json!({"op":"edit","id":memory,"version":1,"content":"Current focus",
        "metadata":{"kind":"skill"}}),
    )
    .await;
    let memories = lib.listed("memories", "Current").await;
    assert_eq!(memories["items"][0]["role"], "memory");
    assert_eq!(memories["items"][0]["links"], json!([first]));
    assert_eq!(lib.listed("skills", "").await["total"], 1);
    lib.harness.finish().await;
}

#[tokio::test]
async fn edits_and_forgetting_share_store_versions_events_and_scope() {
    let lib = Library::start().await;
    let note = lib
        .create(json!({"title":"Project","content":"Draft"}))
        .await;
    let edit = json!({"op":"edit","id":note,"version":1,"content":"Ready"});
    let changed = lib.ok(PROFILE, edit.clone()).await;
    assert_eq!(changed["version"], 2);
    lib.call(PROFILE, edit)
        .await
        .assert_json(409, r#"{"error":"conflict"}"#);
    lib.call(PROFILE, json!({"op":"forget","id":note,"version":1}))
        .await
        .assert_json(409, r#"{"error":"conflict"}"#);
    lib.ok(
        PROFILE,
        json!({"op":"edit","id":note,"version":2,"content":"Ready"}),
    )
    .await;
    for request in [
        json!({"op":"edit","id":note,"version":2,"content":"ghp_0123456789abcdefghijABCDEFGHIJ012345"}),
        json!({"op":"edit","id":note,"version":2,"content":"x","metadata":{"kind":"skill"}}),
        json!({"op":"list","section":"memories","q":"x".repeat(513),"offset":0,"limit":10}),
        json!({"op":"list","section":"memories","q":"","offset":0,"limit":51}),
        json!({"op":"activity","limit":0,"offset":0}),
        json!({"op":"history","id":note,"limit":5,"offset":-1}),
    ] {
        lib.invalid(request).await;
    }
    let previous = lib
        .ok(PROFILE, json!({"op":"read","id":note,"version":1}))
        .await;
    assert_eq!(previous["content"], "Draft");
    let older = lib
        .ok(
            PROFILE,
            json!({"op":"history","id":note,"offset":1,"limit":1}),
        )
        .await;
    assert_eq!(
        older,
        json!({"total":2,"items":[{"version":1,"updated_at":previous["updated_at"]}]})
    );
    let activity = json!({"op":"activity","offset":0,"limit":2});
    let recent = lib.ok(PROFILE, activity.clone()).await;
    assert_eq!(
        recent,
        json!({"total":2,"items":[
            {"id":note,"title":"Project","version":2,"updated_at":changed["updated_at"]},
            {"id":note,"title":"Project","version":1,"updated_at":previous["updated_at"]}
        ]})
    );
    lib.ok(PROFILE, json!({"op":"forget","id":note,"version":2}))
        .await;
    lib.invalid(json!({"op":"read","id":note})).await;
    assert_eq!(lib.ok(PROFILE, activity).await["total"], 0);
    let stored = lib.ok(DOCUMENTS, json!({"op":"read","id":note})).await;
    assert_eq!(stored["status"], "archived");
    assert_eq!(stored["content"], "Ready");
    let events: Vec<(i64, String)> = sqlx::query_as(
        "SELECT actor_id, text FROM croffle.events WHERE kind='document_changed' AND bot_id=$1",
    )
    .bind(lib.bot)
    .fetch_all(&lib.harness.pool)
    .await
    .expect("events");
    assert_eq!(
        events,
        vec![(lib.device, note.to_string()); 3],
        "only create, change, archive"
    );
    let context = lib.ok(DOCUMENTS, json!({"op":"context"})).await;
    for role in ["memory", "user"] {
        let id = &context[role]["id"];
        lib.ok(
            PROFILE,
            json!({"op":"edit","id":id,"version":1,"content":"Before"}),
        )
        .await;
        lib.ok(PROFILE, json!({"op":"forget","id":id,"version":2}))
            .await;
        let cleared = lib.ok(PROFILE, json!({"op":"read","id":id})).await;
        assert_eq!(cleared["status"], "active");
        assert_eq!(cleared["content"], "");
        assert_eq!(
            lib.ok(PROFILE, json!({"op":"read","id":id,"version":2}))
                .await["content"],
            "Before"
        );
    }
    assert_eq!(lib.listed("memories", "").await["total"], 0);
    lib.harness.finish().await;
}

#[tokio::test]
async fn sources_are_navigable_and_skill_activation_requires_the_exact_version() {
    let lib = Library::start().await;
    let pool = &lib.harness.pool;
    let session: i64 =
        sqlx::query_scalar("INSERT INTO croffle.sessions (bot_id) VALUES ($1) RETURNING id")
            .bind(lib.bot)
            .fetch_one(pool)
            .await
            .expect("direct chat");
    let cursors: Vec<i64> = sqlx::query_scalar("INSERT INTO croffle.events (actor_id,bot_id,session_id,approval_id,kind,text) VALUES \
        ($1,$2,$3,0,'user','/run echo private'), ($1,$2,$3,0,'assistant_part','The first part'), \
        ($1,$2,$3,0,'assistant','The end'), ($1,$2,$3,0,'ai_tool','hidden'), ($1,$2,$3,0,'channel','not a direct message') RETURNING cursor")
        .bind(lib.device).bind(lib.bot).bind(session).fetch_all(pool).await.expect("chat messages");
    let skill = lib.create(json!({"title":"Check status","summary":"Procedure","content":"Step one","metadata":{"kind":"skill"},"sources":cursors})).await;
    let sources = json!({"op":"sources","id":skill});
    let response = lib.ok(PROFILE, sources.clone()).await;
    let messages = response["items"].as_array().expect("source list");
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0]["cursor"], cursors[2]);
    assert_eq!(messages[0]["session_id"], session);
    assert_eq!(messages[0]["preview"], "The first part");
    assert_eq!(messages[1]["preview"], "/run");

    // An unarchived chat in an unarchived folder is still unreachable
    // while the folder's parent is archived.
    let parent: i64 = sqlx::query_scalar(
        "WITH outer_folder AS ( \
             INSERT INTO croffle.chat_folders (title, archived) VALUES ('Private', true) RETURNING id \
         ), inner_folder AS ( \
             INSERT INTO croffle.chat_folders (title, parent_id) \
             SELECT 'Notes', id FROM outer_folder RETURNING id, parent_id \
         ) UPDATE croffle.sessions s SET folder_id = f.id FROM inner_folder f \
         WHERE s.id = $1 RETURNING f.parent_id",
    )
    .bind(session)
    .fetch_one(pool)
    .await
    .expect("file under an archived ancestor");
    assert_eq!(lib.ok(PROFILE, sources.clone()).await, json!({"items":[]}));
    sqlx::query("UPDATE croffle.chat_folders SET archived = false WHERE id = $1")
        .bind(parent)
        .execute(pool)
        .await
        .expect("restore ancestor");
    assert_eq!(lib.ok(PROFILE, sources.clone()).await, response);

    sqlx::query("UPDATE croffle.sessions SET archived=true WHERE id=$1")
        .bind(session)
        .execute(pool)
        .await
        .expect("archive");
    assert_eq!(lib.ok(PROFILE, sources).await, json!({"items":[]}));
    sqlx::query("WITH approved AS (INSERT INTO croffle.approvals (session_id,requested_by,action,state,decided_by,decided_at) \
        VALUES ($1,$2,'Enable check status','approved',$2,now()) RETURNING id) \
        INSERT INTO croffle.skill_activations (bot_id,document_id,version,approval_id,approved_by) SELECT $3,$4,1,id,$2 FROM approved")
        .bind(session).bind(lib.device).bind(lib.bot).bind(skill).execute(pool).await.expect("approve exact version");
    assert_eq!(lib.listed("skills", "").await["items"][0]["enabled"], true);
    lib.ok(
        DOCUMENTS,
        json!({"op":"edit","id":skill,"version":1,"content":"Step two"}),
    )
    .await;
    assert_eq!(lib.listed("skills", "").await["items"][0]["enabled"], false);
    lib.harness.finish().await;
}
