//! `POST /api/chat/search` over a real server and database: which messages
//! it finds, how it names and pages them, and what it refuses.

use croffle_engine::auth::Kind;
use croffle_engine::events::Events;
use croffle_proto::v1;
use serde_json::{Value, json};

use crate::fakes::Fakes;
use crate::support::accounts::{Device, finish, start};
use crate::support::mcp;
use crate::support::{self, Harness};

const SEARCH: &str = "/api/chat/search";

struct Setup {
    harness: Harness,
    home: Fakes,
    device: Device,
    events: Events,
    bot: i64,
    chat: i64,
}

impl Setup {
    async fn start() -> Self {
        let (harness, home) = start().await;
        let device = Device::owner(&harness).await;
        let chat = device.bot("Atlas").await["session_id"]
            .as_i64()
            .expect("chat ID");
        let bot = device.get("/api/bots").await[0]["id"]
            .as_i64()
            .expect("bot ID");
        Self {
            events: Events::new(harness.pool.clone()),
            harness,
            home,
            device,
            bot,
            chat,
        }
    }

    /// Stores a message of the first chat; answers its cursor.
    async fn say(&self, kind: &str, text: &str) -> i64 {
        self.say_in(self.chat, kind, text).await
    }

    async fn say_in(&self, chat: i64, kind: &str, text: &str) -> i64 {
        let event = v1::Event {
            kind: kind.to_owned(),
            bot_id: self.bot,
            session_id: chat,
            text: text.to_owned(),
            ..v1::Event::default()
        };
        self.events
            .append(self.device.number, event)
            .await
            .expect("store event")
            .cursor
    }

    /// Adds a chat with the first bot, `columns` set to `values`.
    async fn chat(&self, columns: &str, values: &str) -> i64 {
        let insert = format!(
            "INSERT INTO croffle.sessions (bot_id, is_primary, {columns}) \
             VALUES ({}, false, {values}) RETURNING id",
            self.bot
        );
        sqlx::query_scalar(sqlx::AssertSqlSafe(insert))
            .fetch_one(&self.harness.pool)
            .await
            .expect("add chat")
    }

    async fn search(&self, body: Value) -> Value {
        self.device.post(SEARCH, &body).await
    }

    /// The cursors found for `q`, all on one page.
    async fn find(&self, q: &str) -> Vec<i64> {
        let page = self.search(json!({"q":q})).await;
        assert_eq!(
            (&page["next"], &page["partial"]),
            (&Value::Null, &json!(false))
        );
        cursors(&page)
    }

    async fn finish(self) {
        finish(self.harness).await;
        drop(self.home);
    }
}

fn cursors(page: &Value) -> Vec<i64> {
    page["results"]
        .as_array()
        .expect("results")
        .iter()
        .map(|hit| hit["cursor"].as_i64().expect("cursor"))
        .collect()
}

#[tokio::test]
async fn words_match_literally_in_any_case_and_inside_other_words() {
    let setup = Setup::start().await;
    let asked = setup
        .say(
            "user",
            "내일 주간회의는\n\n  몇 시야? Budget_v2 is 50% done",
        )
        .await;
    let answered = setup
        .say("assistant", "주간 회의록: BUDGET-v2, 500 done")
        .await;

    // Two syllables in the middle of a word.
    let page = setup.search(json!({"q":" 회의 "})).await;
    assert_eq!(cursors(&page), [answered, asked]);
    let hit = &page["results"][1];
    assert_eq!(
        (&hit["session_id"], &hit["bot_id"], &hit["role"]),
        (&json!(setup.chat), &json!(setup.bot), &json!("user"))
    );
    assert_eq!(
        hit["snippet"],
        "내일 주간회의는 몇 시야? Budget_v2 is 50% done"
    );
    assert!(hit["created_at_ms"].as_i64().expect("time") > 0);
    assert_eq!(page["results"][0]["role"], "assistant");

    // Wildcards and other punctuation are characters like any other.
    for (q, expected) in [
        ("budget", vec![answered, asked]),
        ("budget_v2", vec![asked]),
        ("Budget-V2", vec![answered]),
        ("budget v2", vec![answered, asked]),
        ("50%", vec![asked]),
        ("0%", vec![asked]),
        ("%d", vec![]),
        ("_v", vec![asked]),
        ("t%v", vec![]),
        (r"\\", vec![]),
        ("시야?", vec![asked]),
        // Every word in the same message, in any order.
        ("DONE 회의 50", vec![answered, asked]),
        ("done 회의록 budget", vec![answered]),
        ("회의록 시야", vec![]),
    ] {
        assert_eq!(setup.find(q).await, expected, "{q}");
    }

    // The snippet starts a little before the first match.
    let far = setup
        .say(
            "assistant",
            &format!("{}needle{}", "가 ".repeat(300), " 나".repeat(300)),
        )
        .await;
    let page = setup.search(json!({"q":"needle"})).await;
    assert_eq!(cursors(&page), [far]);
    let snippet = page["results"][0]["snippet"].as_str().expect("snippet");
    assert!(snippet.starts_with("…") && snippet.ends_with("…"));
    assert!(snippet.contains("가 needle 나"), "{snippet}");
    assert!(snippet.chars().count() <= 202);
    setup.finish().await;
}

#[tokio::test]
async fn only_messages_of_chats_in_the_list_are_found() {
    let setup = Setup::start().await;
    let mut shown = Vec::new();
    let user = setup.say("user", "harbor").await;
    shown.push(user);
    for (kind, text) in [
        ("ai_started", ""),
        ("ai_delta", "harbor"),
        ("ai_tool", "/read harbor"),
        ("result", "harbor"),
        ("notice", "harbor"),
    ] {
        setup.say(kind, text).await;
    }
    // A long reply is stored in parts; each names its own place.
    setup.say("assistant_part", "first").await;
    shown.push(setup.say("assistant_part", "to the harbor").await);
    setup.say("assistant", "last").await;
    // A scheduled prompt is none of the user's messages, its reply counts.
    let prompt = setup.say("scheduled", "harbor").await;
    setup.say("ai_started", &prompt.to_string()).await;
    shown.push(setup.say("assistant", "Harbor closed").await);
    // Parts stored before a reply failed or was stopped stay in the chat.
    for (ending, code) in [("ai_failed", "unavailable"), ("ai_cancelled", "")] {
        setup.say("ai_started", "").await;
        shown.push(setup.say("assistant_part", "harbor so far").await);
        setup.say(ending, code).await;
    }

    let folder = async |parent: Option<i64>, archived: bool| -> i64 {
        sqlx::query_scalar(
            "INSERT INTO croffle.chat_folders (title, parent_id, archived) \
             VALUES ('Trip', $1, $2) RETURNING id",
        )
        .bind(parent)
        .bind(archived)
        .fetch_one(&setup.harness.pool)
        .await
        .expect("add folder")
    };
    let open = folder(None, false).await;
    let archived = folder(None, true).await;
    let inside = folder(Some(archived), false).await;
    let filed = setup.chat("folder_id", &open.to_string()).await;
    shown.push(setup.say_in(filed, "user", "harbor").await);
    // A hidden chat is out of the list, not out of reach.
    let aside = setup
        .chat("hidden, folder_id", &format!("true, {inside}"))
        .await;
    shown.push(setup.say_in(aside, "user", "harbor").await);
    for (columns, values) in [
        ("channel_only", "true".to_owned()),
        ("archived", "true".to_owned()),
        ("folder_id", archived.to_string()),
        ("folder_id", inside.to_string()),
    ] {
        let hidden = setup.chat(columns, &values).await;
        setup.say_in(hidden, "user", "harbor").await;
        setup.say_in(hidden, "assistant", "harbor").await;
    }
    shown.reverse();
    // By the trigram indexes or not, the answer is the same.
    assert_eq!(setup.find("harbor").await, shown);
    assert_eq!(setup.find("ha").await, shown);

    // Archiving hides a chat's messages at once, restoring brings them back.
    let archive =
        |archived: bool| json!({"op":"archive","kind":"chat","id":filed,"archived":archived});
    setup.device.post("/api/chat/tree", &archive(true)).await;
    let rest: Vec<i64> = [&shown[..1], &shown[2..]].concat();
    assert_eq!(setup.find("harbor").await, rest);
    setup.device.post("/api/chat/tree", &archive(false)).await;
    assert_eq!(setup.find("harbor").await, shown);

    // With its bot every chat goes.
    let deleted = setup
        .device
        .post("/api/bots/delete", &json!({"bot_id":setup.bot}))
        .await;
    assert_eq!(deleted, json!({"ok":true}));
    assert_eq!(setup.find("harbor").await, [0; 0]);
    setup.finish().await;
}

#[tokio::test]
async fn an_imported_message_in_parts_is_one_result_the_app_can_open() {
    let setup = Setup::start().await;
    let filler = "가나다 ".repeat(1700);
    let long = format!("lantern {filler}lantern {filler}end");
    let body = json!({"name":"Finch", "chats":[{"title":"Past", "messages":[
        {"role":"user", "text":long, "created_at_ms":5000},
        {"role":"assistant", "text":"no light", "created_at_ms":6000},
    ]}]});
    let import = setup.device.write("/api/bots/import", &body).await;
    assert_eq!(import.status, 201);
    // Imported chats start archived.
    assert_eq!(setup.find("lantern").await, [0; 0]);
    let (chat, last): (i64, i64) =
        sqlx::query_as("SELECT session_id, cursor FROM croffle.events WHERE kind = 'import_user'")
            .fetch_one(&setup.harness.pool)
            .await
            .expect("the imported message");
    let restore = json!({"op":"archive","kind":"chat","id":chat,"archived":false});
    setup.device.post("/api/chat/tree", &restore).await;

    for q in ["lantern", "la"] {
        let page = setup.search(json!({"q":q})).await;
        assert_eq!(cursors(&page), [last], "{q}");
        let hit = &page["results"][0];
        assert_eq!(
            (&hit["session_id"], &hit["role"], &hit["created_at_ms"]),
            (&json!(chat), &json!("user"), &json!(5000))
        );
        assert!(
            hit["snippet"]
                .as_str()
                .expect("snippet")
                .contains("lantern")
        );
    }
    setup.finish().await;
}

#[tokio::test]
async fn pages_go_on_without_gaps_or_repeats() {
    let setup = Setup::start().await;
    let mut stored = Vec::new();
    for n in 0..45 {
        stored.push(setup.say("user", &format!("ticket {n}")).await);
        setup.say("assistant", "noted").await;
    }
    stored.reverse();
    for q in ["ticket", "ti"] {
        let mut found = Vec::new();
        let mut body = json!({"q":q});
        for (size, more) in [(20, true), (20, true), (5, false)] {
            let page = setup.search(body.clone()).await;
            let cursors = cursors(&page);
            assert_eq!(cursors.len(), size);
            assert_eq!(page["partial"], false);
            assert_eq!(page["next"].is_i64(), more);
            body["before"] = page["next"].clone();
            found.extend(cursors);
        }
        assert_eq!(found, stored, "{q}");
    }
    setup.finish().await;
}

#[tokio::test]
async fn only_an_active_device_with_a_valid_query_can_search() {
    let setup = Setup::start().await;
    let addr = setup.harness.addr();
    let body = r#"{"q":"harbor"}"#;
    let json = "Content-Type: application/json";
    support::request_with_body(addr, "POST", SEARCH, &[json], body)
        .await
        .assert_json(401, r#"{"error":"unauthorized"}"#);
    let (_, node) = mcp::pair(&setup.harness, Kind::Node).await;
    let node = format!("Authorization: Bearer {node}");
    support::request_with_body(addr, "POST", SEARCH, &[json, &node], body)
        .await
        .assert_json(403, r#"{"error":"forbidden"}"#);

    for body in [
        json!({}),
        json!({"q":""}),
        json!({"q":" a "}),
        json!({"q":"a".repeat(257)}),
        json!({"q":"a b c d e f g h i"}),
        json!({"q":"two\nlines"}),
        json!({"q":"harbor", "before":0}),
        json!({"q":"harbor", "before":null}),
        json!({"q":"harbor", "session_id":setup.chat}),
    ] {
        let response = setup.device.write(SEARCH, &body).await;
        assert_eq!(response.status, 400, "{body}");
    }
    let most = format!("a b c d e f g {}", "h".repeat(242));
    assert_eq!(setup.find(&most).await, [0; 0]);
    setup.finish().await;
}
