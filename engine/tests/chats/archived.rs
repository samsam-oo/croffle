//! Archived private chats over the authenticated account API, without restoring.

use croffle_engine::auth::Kind;
use croffle_engine::db::{self, PgPool};
use croffle_engine::events::Events;
use croffle_proto::v1;
use serde_json::{Value, json};

use crate::fakes::Fakes;
use crate::support::accounts::{Device, finish, parsed, repeat_ids, start};
use crate::support::mcp;
use crate::support::{self, Harness, TestDb};

const ARCHIVED: &str = "/api/chat/archived";
const TREE: &str = "/api/chat/tree";

struct Setup {
    harness: Harness,
    _home: Fakes,
    device: Device,
    bot: i64,
    chat: i64,
}

impl Setup {
    async fn start() -> Self {
        let (harness, home) = start().await;
        let device = Device::owner(&harness).await;
        let chat = device.bot("Atlas").await["session_id"]
            .as_i64()
            .expect("chat");
        let bot = device.get("/api/bots").await[0]["id"]
            .as_i64()
            .expect("bot");
        Self {
            harness,
            _home: home,
            device,
            bot,
            chat,
        }
    }

    async fn chat(&self, title: &str, folder: Option<i64>, members: &[i64]) -> i64 {
        self.device
            .post(
                TREE,
                &json!({"op":"chat", "bot_id":self.bot,
            "members":members, "title":title, "folder_id":folder}),
            )
            .await["id"]
            .as_i64()
            .expect("chat ID")
    }

    async fn folder(&self, title: &str, parent: Option<i64>) -> i64 {
        let id = self
            .device
            .post(TREE, &json!({"op":"folder", "title":title}))
            .await["id"]
            .as_i64()
            .expect("folder ID");
        if parent.is_some() {
            self.device
                .post(
                    TREE,
                    &json!({"op":"move", "kind":"folder", "id":id,
                "folder_id":parent}),
                )
                .await;
        }
        id
    }

    async fn archive(&self, kind: &str, id: i64, archived: bool) {
        self.device
            .post(
                TREE,
                &json!({"op":"archive", "kind":kind,
            "id":id, "archived":archived}),
            )
            .await;
    }

    async fn say(&self, chat: i64, kind: &str, text: &str) -> i64 {
        Events::new(self.harness.pool.clone())
            .append(
                self.device.number,
                v1::Event {
                    kind: kind.to_owned(),
                    bot_id: self.bot,
                    session_id: chat,
                    text: text.to_owned(),
                    ..v1::Event::default()
                },
            )
            .await
            .expect("store event")
            .cursor
    }

    async fn list(&self, body: Value) -> Value {
        self.device.post(ARCHIVED, &body).await
    }

    async fn finish(self) {
        finish(self.harness).await;
    }
}

fn ids(page: &Value) -> Vec<i64> {
    page["chats"]
        .as_array()
        .expect("chats")
        .iter()
        .map(|chat| chat["id"].as_i64().expect("chat ID"))
        .collect()
}

#[tokio::test]
async fn archive_includes_ancestors_but_not_hidden_channels_or_deleted_chats() {
    let setup = Setup::start().await;
    let outer = setup.folder("보관", None).await;
    let inner = setup.folder("프로젝트", Some(outer)).await;
    let inherited = setup.chat("주간회의 자료", Some(inner), &[]).await;
    setup
        .say(inherited, "user", "다음회의 준비율은 50%_done 입니다")
        .await;
    setup.archive("folder", outer, true).await;
    let own = setup.chat("개인 기록", None, &[]).await;
    setup
        .say(own, "assistant", "주간회의록을 검토했습니다 Budget_v2")
        .await;
    setup.archive("chat", own, true).await;
    let hidden = setup.chat("주간회의 숨김", Some(inner), &[]).await;
    setup
        .device
        .post(TREE, &json!({"op":"hide", "id":hidden, "hidden":true}))
        .await;
    // A hidden chat remains open even if its ancestor is later archived.
    setup.archive("folder", outer, false).await;
    setup.archive("folder", outer, true).await;
    let channel: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, channel_only, archived, title) \
         VALUES ($1, false, true, true, '주간회의 channel') RETURNING id",
    )
    .bind(setup.bot)
    .fetch_one(&setup.harness.pool)
    .await
    .expect("channel");
    setup.say(channel, "user", "주간회의").await;
    // A tool result or an unfinished streamed delta is not searchable text.
    setup.say(own, "ai_delta", "비밀찾기").await;
    setup.say(own, "result", "도구찾기").await;
    assert_eq!(ids(&setup.list(json!({"q":"회의"})).await), [inherited]);
    assert_eq!(
        ids(&setup.list(json!({"q":"atlas"})).await),
        [own, inherited]
    );
    let metadata = setup.list(json!({"q":"보관 프로젝트"})).await;
    assert_eq!(ids(&metadata), [inherited]);
    assert_eq!(metadata["chats"][0]["message_match"], Value::Null);
    let title_only = setup.list(json!({"q":"개인","search_messages":true})).await;
    assert_eq!(ids(&title_only), [own]);
    assert_eq!(title_only["chats"][0]["message_match"], Value::Null);
    assert!(ids(&setup.list(json!({"q":"50%_d"})).await).is_empty());
    let messages = setup.list(json!({"q":"회의","search_messages":true})).await;
    assert_eq!(ids(&messages), [own, inherited]);
    assert_eq!(messages["chats"][0]["message_match"]["role"], "assistant");
    assert!(
        messages["chats"][0]["message_match"]["snippet"]
            .as_str()
            .expect("snippet")
            .contains("회의록")
    );
    assert_eq!(messages["chats"][1]["message_match"]["role"], "user");
    assert_eq!(
        ids(&setup
            .list(json!({"q":"50%_d","search_messages":true}))
            .await),
        [inherited]
    );
    assert_eq!(
        ids(&setup
            .list(json!({"q":"budget_V2","search_messages":true}))
            .await),
        [own]
    );
    assert!(
        ids(&setup
            .list(json!({"q":"50%xd","search_messages":true}))
            .await)
        .is_empty()
    );
    for q in ["비밀찾기", "도구찾기", "channel"] {
        assert!(
            ids(&setup.list(json!({"q":q,"search_messages":true})).await).is_empty(),
            "{q}"
        );
    }
    assert_eq!(
        ids(&setup.list(json!({"archived_by_folder":true})).await),
        [inherited]
    );
    assert_eq!(
        ids(&setup.list(json!({"archived_by_folder":false})).await),
        [own]
    );
    let page = setup.list(json!({"folder_id":inner})).await;
    assert_eq!(ids(&page), [inherited]);
    let row = &page["chats"][0];
    assert_eq!(row["archived"], false);
    assert_eq!(row["archived_by_folder"], true);
    setup.archive("chat", inherited, true).await;
    assert_eq!(
        ids(&setup.list(json!({"archived_by_folder":false})).await),
        [own]
    );
    assert_eq!(
        row["folder_path"],
        json!([
            {"id":outer,"title":"보관","archived":true},
            {"id":inner,"title":"프로젝트","archived":false},
        ])
    );
    assert_eq!(
        row["archived_at_ms"].as_i64(),
        archive_stamp(&setup.harness.pool, "chat_folders", outer).await
    );
    // Reading the archive neither restores chats nor changes active search.
    let active = setup
        .device
        .post("/api/chat/search", &json!({"q":"회의"}))
        .await;
    assert!(active["results"].as_array().expect("results").is_empty());
    setup
        .device
        .post("/api/bots/delete", &json!({"bot_id":setup.bot}))
        .await;
    assert!(ids(&setup.list(json!({})).await).is_empty());
    setup.finish().await;
}

#[tokio::test]
async fn archive_filters_sorts_and_keyset_pages_have_stable_ties() {
    let setup = Setup::start().await;
    let second_chat = setup.device.bot("Birch").await["session_id"]
        .as_i64()
        .expect("chat");
    let bots = setup.device.get("/api/bots").await;
    let second = bots[1]["id"].as_i64().expect("second bot");
    let folder = setup.folder("Plans", None).await;
    let a = setup.chat("같은 제목", None, &[]).await;
    let b = setup
        .chat("같은 제목", Some(folder), &[setup.bot, second])
        .await;
    let c = setup.chat("나중 제목", None, &[]).await;
    for chat in [a, b, c] {
        setup.archive("chat", chat, true).await;
    }
    sqlx::query("UPDATE croffle.sessions SET created_at = to_timestamp(1000) WHERE id = ANY($1)")
        .bind([a, b, c].as_slice())
        .execute(&setup.harness.pool)
        .await
        .expect("equal dates");
    for (id, date) in [(a, 100_i64), (b, 200), (c, 200)] {
        sqlx::query("UPDATE croffle.session_records SET archived_at_ms = $1 WHERE id = $2")
            .bind(date)
            .bind(id)
            .execute(&setup.harness.pool)
            .await
            .expect("archive date fixture");
    }
    // Equal activity and creation keys are resolved by ID, never offset.
    for (sort, expected) in [
        ("activity_desc", vec![c, b, a]),
        ("created_desc", vec![c, b, a]),
        ("created_asc", vec![a, b, c]),
        ("archived_desc", vec![c, b, a]),
        ("archived_asc", vec![a, b, c]),
        ("title_asc", vec![a, b, c]),
    ] {
        let mut body = json!({"sort":sort,"limit":1});
        let mut found = Vec::new();
        for index in 0..3 {
            let page = setup.list(body.clone()).await;
            found.extend(ids(&page));
            assert_eq!(page["next"].is_object(), index < 2, "{sort}");
            body["after"] = page["next"].clone();
        }
        assert_eq!(found, expected, "{sort}");
    }
    assert_eq!(
        ids(&setup.list(json!({"kind":"group", "bot_id":second})).await),
        [b]
    );
    assert_eq!(ids(&setup.list(json!({"folder_id":null})).await), [c, a]);
    assert_eq!(ids(&setup.list(json!({"folder_id":folder})).await), [b]);
    assert_eq!(ids(&setup.list(json!({"q":"birch"})).await), [b]);
    assert_eq!(ids(&setup.list(json!({"q":"plans"})).await), [b]);
    assert_eq!(
        ids(&setup
            .list(json!({"created_from_ms":1_000_000,"created_to_ms":1_000_001}))
            .await),
        [c, b, a]
    );
    assert!(ids(&setup.list(json!({"created_to_ms":1_000_000})).await).is_empty());
    assert_eq!(
        ids(&setup
            .list(json!({"archived_from_ms":100,"archived_to_ms":200}))
            .await),
        [a]
    );
    assert_eq!(
        ids(&setup.list(json!({"archived_from_ms":200})).await),
        [c, b]
    );
    sqlx::query("UPDATE croffle.session_records SET archived_at_ms = NULL WHERE id = $1")
        .bind(a)
        .execute(&setup.harness.pool)
        .await
        .expect("unknown legacy archive date");
    assert_eq!(
        ids(&setup.list(json!({"archived_from_ms":0})).await),
        [c, b]
    );
    let dated = setup.list(json!({"sort":"archived_desc"})).await;
    assert_eq!(ids(&dated), [c, b, a]);
    assert_eq!(dated["chats"][2]["archived_at_ms"], Value::Null);
    assert_eq!(dated["chats"][2]["first_message_at_ms"], Value::Null);
    assert_eq!(dated["chats"][2]["last_activity_at_ms"], Value::Null);
    sqlx::query("UPDATE croffle.session_records SET archived_at_ms = NULL WHERE id = $1")
        .bind(b)
        .execute(&setup.harness.pool)
        .await
        .expect("second unknown archive date");
    let mut body = json!({"sort":"archived_asc","limit":1});
    let mut oldest = Vec::new();
    for index in 0..3 {
        let page = setup.list(body.clone()).await;
        oldest.extend(ids(&page));
        if index < 2 {
            assert_eq!(page["next"]["unknown"], index == 1);
        }
        body["after"] = page["next"].clone();
    }
    assert_eq!(oldest, [c, a, b]);
    let page = setup.list(json!({"kind":"group"})).await;
    assert_eq!(
        page["chats"][0]["bots"],
        json!([
            {"id":setup.bot,"name":"Atlas"}, {"id":second,"name":"Birch"}
        ])
    );
    let first = setup.list(json!({"limit":1})).await;
    assert_eq!(
        setup
            .device
            .write(
                ARCHIVED,
                &json!({
                    "sort":"title_asc","after":first["next"]
                })
            )
            .await
            .status,
        400
    );
    let newer = setup.chat("새 기록", None, &[]).await;
    setup.archive("chat", newer, true).await;
    // A new message cannot move a later chat ahead of the page cursor.
    setup
        .say(a, "user", "new activity after the first page")
        .await;
    let next = setup.list(json!({"limit":10,"after":first["next"]})).await;
    assert_eq!(ids(&next), [b, a]);
    assert_eq!(next["chats"][1]["message_count"], 0);
    assert_eq!(next["chats"][1]["last_message"], Value::Null);
    // Unarchived primaries of either bot never appear.
    assert!(!ids(&setup.list(json!({})).await).contains(&second_chat));
    setup.finish().await;
}

#[tokio::test]
async fn archive_dates_counts_and_previews_use_visible_logical_messages() {
    let setup = Setup::start().await;
    assert_eq!(
        setup
            .device
            .write(
                "/api/bots/import",
                &json!({"name":"Imported", "chats":[
                    {"title":"과거회의", "messages":[
                        {"role":"user", "text":format!("수입검색 {}", "회의 ".repeat(3000)), "created_at_ms":0},
                        {"role":"assistant", "text":"검토\n  완료", "created_at_ms":6000}
                    ]}
                ]})
            )
            .await
            .status,
        201
    );
    let imported = setup.list(json!({"q":"과거회의"})).await;
    let row = &imported["chats"][0];
    assert_eq!(row["message_count"], 2);
    assert_eq!(row["first_message_at_ms"], 6000);
    assert_eq!(row["last_message_at_ms"], 6000);
    assert_eq!(row["last_message"]["text"], "검토 완료");
    assert_eq!(row["last_message"]["created_at_ms"], 6000);
    assert_eq!(row["message_match"], Value::Null);
    let message_page = setup
        .list(json!({"q":"수입검색","search_messages":true}))
        .await;
    let hit = &message_page["chats"][0]["message_match"];
    let imported_terminal: i64 =
        sqlx::query_scalar("SELECT cursor FROM croffle.events WHERE kind = 'import_user'")
            .fetch_one(&setup.harness.pool)
            .await
            .expect("imported message terminal");
    assert_eq!(hit["cursor"], imported_terminal);
    assert_eq!(hit["role"], "user");
    assert_eq!(hit["created_at_ms"], 0);
    assert!(
        hit["snippet"]
            .as_str()
            .expect("import snippet")
            .chars()
            .count()
            <= 202
    );
    assert!(row["created_at_ms"].as_i64().expect("creation time") > 0);
    assert!(row["archived_at_ms"].as_i64().expect("archive time") > 0);
    let chat = setup.chat("New chat", None, &[]).await;
    setup.say(chat, "user", "첫 메시지 제목").await;
    setup.say(chat, "ai_started", "").await;
    setup.say(chat, "ai_boundary", "12").await;
    setup.say(chat, "ai_tool", "/history").await;
    setup.say(chat, "result", "ok").await;
    // Finished reply chunks are committed together, after the tool events.
    setup.say(chat, "assistant_part", "before tool ").await;
    let reply = setup.say(chat, "assistant", "마지막 답변").await;
    setup.archive("chat", chat, true).await;
    let row = setup.list(json!({"q":"첫 메시지"})).await["chats"][0].clone();
    assert_eq!(row["title"], "첫 메시지 제목");
    assert_eq!(row["message_count"], 2);
    assert_eq!(row["last_message"]["cursor"], reply);
    assert_eq!(row["last_message"]["text"], "마지막 답변");
    // A real own-bot command still hides arguments, including argument
    // mentions, through the archive's shared latest-message loader.
    setup
        .say(
            chat,
            "user",
            "@Atlas /run@2 echo private arguments @Unknown",
        )
        .await;
    let row = setup.list(json!({"q":"첫 메시지"})).await["chats"][0].clone();
    assert_eq!(row["last_message"]["text"], "@Atlas /run@2");
    // Taking a message back removes it from all archive-derived fields.
    let removed = setup.say(chat, "user", "사라질단어").await;
    setup.say(chat, "assistant", "사라질답변").await;
    let seen: i64 = sqlx::query_scalar("SELECT max(cursor) FROM croffle.events")
        .fetch_one(&setup.harness.pool)
        .await
        .expect("latest event");
    setup
        .device
        .post(
            "/api/chat/rewind",
            &json!({"session_id":chat,
        "cursor":removed,"seen":seen}),
        )
        .await;
    assert!(
        ids(&setup
            .list(json!({"q":"사라질","search_messages":true}))
            .await)
        .is_empty()
    );
    let row = setup.list(json!({"q":"첫 메시지"})).await["chats"][0].clone();
    assert_eq!(row["message_count"], 3);
    assert_eq!(row["last_message"]["text"], "@Atlas /run@2");
    setup.finish().await;
}

#[tokio::test]
async fn archive_echoes_displayed_title_cursors_with_long_multibyte_queries() {
    let setup = Setup::start().await;
    let mut expected = Vec::new();
    for _ in 0..2 {
        let chat = setup.chat("New chat", None, &[]).await;
        // A displayed title can be derived from user input containing tabs
        // and newlines; its returned cursor must always be accepted back.
        setup
            .say(chat, "user", &format!("첫줄\n둘째줄\t{}", "🧇".repeat(300)))
            .await;
        setup.archive("chat", chat, true).await;
        expected.push(chat);
    }
    let q = "🧇".repeat(256);
    let first = setup
        .list(json!({"q":q,"search_messages":true,"sort":"title_asc","limit":1}))
        .await;
    assert_eq!(ids(&first), expected[..1]);
    let body =
        json!({"q":q,"search_messages":true,"sort":"title_asc","limit":1,"after":first["next"]});
    let encoded = body.to_string().replace("🧇", r"\ud83e\uddc7");
    assert!(encoded.len() > 4096);
    let auth = format!("Authorization: Bearer {}", setup.device.key);
    let second = parsed(
        support::request_with_body(
            setup.device.addr,
            "POST",
            ARCHIVED,
            &["Content-Type: application/json", &auth],
            &encoded,
        )
        .await,
        200,
    );
    assert_eq!(ids(&second), expected[1..]);
    assert_eq!(second["next"], Value::Null);
    assert_eq!(second["chats"][0]["message_match"]["role"], "user");
    setup.finish().await;
}

#[tokio::test]
async fn archive_search_windows_decode_once_and_strip_clipped_tokens() {
    let setup = Setup::start().await;
    let chat = setup.chat("검색기록", None, &[]).await;
    let text = format!(
        "{} #[9223372036854775807:{}] needle #[42:%23%5B7:안%5D]",
        "가".repeat(500),
        "%23".repeat(120)
    );
    let cursor = setup.say(chat, "user", &text).await;
    setup.archive("chat", chat, true).await;
    let page = setup
        .list(json!({"q":"needle","search_messages":true}))
        .await;
    assert_eq!(ids(&page), [chat]);
    assert_eq!(page["chats"][0]["message_match"]["cursor"], cursor);
    assert_eq!(
        page["chats"][0]["message_match"]["snippet"],
        format!("…{} needle ##[7:안]", "#".repeat(121))
    );
    let clipped = format!(
        "needle {}#[9223372036854775807:{}]",
        " ".repeat(360),
        "%23".repeat(120)
    );
    setup.say(chat, "assistant", &clipped).await;
    let page = setup
        .list(json!({"q":"needle","search_messages":true}))
        .await;
    assert_eq!(page["chats"][0]["message_match"]["snippet"], "needle…");
    // Matching still uses the stored source, not the shortened display text.
    let page = setup
        .list(json!({"q":"9223372036854775807","search_messages":true}))
        .await;
    assert_eq!(ids(&page), [chat]);
    assert!(
        !page["chats"][0]["message_match"]["snippet"]
            .as_str()
            .expect("snippet")
            .contains("9223372036854775807")
    );
    let stored: String = sqlx::query_scalar("SELECT text FROM croffle.events WHERE cursor = $1")
        .bind(cursor)
        .fetch_one(&setup.harness.pool)
        .await
        .expect("stored text");
    assert_eq!(stored, text);
    setup.finish().await;
}

#[tokio::test]
async fn archive_title_pages_keep_raw_order_without_raw_title_cursors() {
    let setup = Setup::start().await;
    let literal = setup.chat("! ordinary", None, &[]).await;
    setup.archive("chat", literal, true).await;
    let mut derived = Vec::new();
    for id in [42, 43] {
        let chat = setup.chat("New chat", None, &[]).await;
        setup
            .say(chat, "user", &format!("#[{id}:{}]", "%23".repeat(120)))
            .await;
        setup.archive("chat", chat, true).await;
        derived.push(chat);
    }
    let nested = setup.chat("New chat", None, &[]).await;
    setup.say(nested, "user", "#[44:%23%5B7:안%5D]").await;
    setup.archive("chat", nested, true).await;
    let explicit = setup.chat("#[45:Literal]", None, &[]).await;
    setup.archive("chat", explicit, true).await;
    let mut expected = vec![literal];
    expected.extend(derived);
    expected.push(nested);
    expected.push(explicit);
    let mut after = Value::Null;
    for (index, chat) in expected.iter().enumerate() {
        let mut body = json!({"sort":"title_asc","limit":1});
        if !after.is_null() {
            body["after"] = after;
        }
        let page = setup.list(body).await;
        assert_eq!(ids(&page), [*chat]);
        let title = match index {
            0 => "! ordinary".to_owned(),
            1 | 2 => "#".repeat(80),
            3 => "##[7:안]".to_owned(),
            _ => "#[45:Literal]".to_owned(),
        };
        assert_eq!(page["chats"][0]["title"], title);
        after = page["next"].clone();
        if index + 1 < expected.len() {
            assert_eq!(after["title"], title);
        } else {
            assert_eq!(after, Value::Null);
        }
    }
    // Longer raw fetches must not broaden the old 120-character title match.
    let tail = setup.chat("New chat", None, &[]).await;
    setup
        .say(tail, "user", &format!("{} #[42:needle]", "앞".repeat(121)))
        .await;
    setup.archive("chat", tail, true).await;
    assert!(ids(&setup.list(json!({"q":"needle"})).await).is_empty());
    setup.finish().await;
}

#[tokio::test]
async fn archive_requires_an_active_device_and_valid_bounded_json() {
    let setup = Setup::start().await;
    let json_header = "Content-Type: application/json";
    support::request_with_body(setup.device.addr, "POST", ARCHIVED, &[json_header], "{}")
        .await
        .assert_json(401, r#"{"error":"unauthorized"}"#);
    let (_, node) = mcp::pair(&setup.harness, Kind::Node).await;
    let node = format!("Authorization: Bearer {node}");
    support::request_with_body(
        setup.device.addr,
        "POST",
        ARCHIVED,
        &[json_header, &node],
        "{}",
    )
    .await
    .assert_json(403, r#"{"error":"forbidden"}"#);
    let auth = format!("Authorization: Bearer {}", setup.device.key);
    assert_eq!(
        support::request_with_body(
            setup.device.addr,
            "POST",
            ARCHIVED,
            &[json_header, &auth, "Origin: https://other.example.com"],
            "{}"
        )
        .await
        .status,
        403
    );
    assert_eq!(
        support::raw_request_with_body(setup.device.addr, "POST", ARCHIVED, &[&auth], "{}")
            .await
            .status,
        404
    );
    assert_eq!(
        support::request_with_body(
            setup.device.addr,
            "POST",
            ARCHIVED,
            &[json_header, &auth],
            &json!({"padding":"a".repeat(8193)}).to_string()
        )
        .await
        .status,
        413
    );
    for body in [
        json!({"q":null}),
        json!({"q":""}),
        json!({"q":"a"}),
        json!({"q":"a".repeat(257)}),
        json!({"q":"a b c d e f g h i"}),
        json!({"q":"two\nlines"}),
        json!({"limit":0}),
        json!({"limit":101}),
        json!({"limit":null}),
        json!({"bot_id":0}),
        json!({"folder_id":-1}),
        json!({"kind":"room"}),
        json!({"sort":"unknown"}),
        json!({"after":null}),
        json!({"search_messages":null}),
        json!({"search_messages":"true"}),
        json!({"archived_by_folder":null}),
        json!({"archived_by_folder":0}),
        json!({"created_from_ms":5,"created_to_ms":5}),
        json!({"archived_to_ms":-1}),
        json!({"unknown":true}),
        json!({"after":{"id":1}}),
    ] {
        assert_eq!(
            setup.device.write(ARCHIVED, &body).await.status,
            400,
            "{body}"
        );
    }
    let unknown = format!("Authorization: Bearer {}", "00".repeat(32));
    assert_eq!(
        support::request_with_body(
            setup.device.addr,
            "POST",
            ARCHIVED,
            &[json_header, &unknown],
            "{}"
        )
        .await
        .status,
        401
    );
    let revoked = setup
        .device
        .write(
            &format!("/api/devices/{}/revoke", setup.device.number),
            &json!({}),
        )
        .await;
    assert_eq!(revoked.status, 200);
    assert!(revoked.body.is_empty());
    assert_eq!(setup.device.write(ARCHIVED, &json!({})).await.status, 401);
    setup.finish().await;
}

#[tokio::test]
async fn archive_is_isolated_between_accounts_with_colliding_chat_ids() {
    let setup = Setup::start().await;
    setup.say(setup.chat, "user", "owner전용회의").await;
    setup.archive("chat", setup.chat, true).await;
    let member = setup.device.invite("archive_member").await;
    repeat_ids(
        &setup.harness.db,
        &[("bot_records", setup.bot), ("session_records", setup.chat)],
    )
    .await;
    let chat = member.bot("Member").await["session_id"]
        .as_i64()
        .expect("member chat");
    member
        .post(
            TREE,
            &json!({"op":"archive","kind":"chat","id":chat,"archived":true}),
        )
        .await;
    assert_eq!(
        chat, setup.chat,
        "fixture must exercise overlapping chat IDs"
    );
    assert!(
        ids(&member
            .post(ARCHIVED, &json!({"q":"owner전용","search_messages":true}))
            .await)
        .is_empty()
    );
    let page = member.post(ARCHIVED, &json!({})).await;
    assert_eq!(ids(&page), [chat]);
    assert_eq!(page["chats"][0]["bots"][0]["name"], "Member");
    assert_eq!(page["chats"][0]["message_count"], 0);
    assert_eq!(
        setup.list(json!({})).await["chats"][0]["bots"][0]["name"],
        "Atlas"
    );
    setup.finish().await;
}

async fn archive_stamp(pool: &PgPool, table: &'static str, id: i64) -> Option<i64> {
    let query = format!("SELECT archived_at_ms FROM croffle.{table} WHERE id = $1");
    sqlx::query_scalar(sqlx::AssertSqlSafe(query))
        .bind(id)
        .fetch_one(pool)
        .await
        .expect("archive date")
}

#[tokio::test]
async fn archive_date_migration_keeps_legacy_unknown_and_tracks_future_transitions() {
    let database = TestDb::create().await;
    let pool = database.pool().await;
    db::migrator()
        .run_to(178, pool.raw())
        .await
        .expect("schema before archive dates");
    let device: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.devices (kind,key_hash) VALUES ('device',$1) RETURNING id",
    )
    .bind(vec![9_u8; 32])
    .fetch_one(&pool)
    .await
    .expect("device");
    let bot: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.bots (name,created_by) VALUES ('Legacy',$1) RETURNING id",
    )
    .bind(device)
    .fetch_one(&pool)
    .await
    .expect("bot");
    let chat: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id,archived) VALUES ($1,true) RETURNING id",
    )
    .bind(bot)
    .fetch_one(&pool)
    .await
    .expect("old archived chat");
    let folder: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.chat_folders (title,archived) VALUES ('Legacy',true) RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("old archived folder");
    db::migrate(&pool).await.expect("upgrade archive dates");
    for (table, id) in [("session_records", chat), ("chat_folders", folder)] {
        assert_eq!(archive_stamp(&pool, table, id).await, None);
        let query = format!("UPDATE croffle.{table} SET archived = $1 WHERE id = $2");
        sqlx::query(sqlx::AssertSqlSafe(query.as_str()))
            .bind(true)
            .bind(id)
            .execute(&pool)
            .await
            .expect("same archive");
        assert_eq!(archive_stamp(&pool, table, id).await, None);
        sqlx::query(sqlx::AssertSqlSafe(query.as_str()))
            .bind(false)
            .bind(id)
            .execute(&pool)
            .await
            .expect("restore");
        assert_eq!(archive_stamp(&pool, table, id).await, None);
        sqlx::query(sqlx::AssertSqlSafe(query.as_str()))
            .bind(true)
            .bind(id)
            .execute(&pool)
            .await
            .expect("archive again");
        let stamp = archive_stamp(&pool, table, id)
            .await
            .expect("new archive time");
        assert!(stamp > 0);
        sqlx::query(sqlx::AssertSqlSafe(query.as_str()))
            .bind(true)
            .bind(id)
            .execute(&pool)
            .await
            .expect("idempotent archive");
        assert_eq!(archive_stamp(&pool, table, id).await, Some(stamp));
        sqlx::query(sqlx::AssertSqlSafe(query.as_str()))
            .bind(false)
            .bind(id)
            .execute(&pool)
            .await
            .expect("restore again");
        assert_eq!(archive_stamp(&pool, table, id).await, None);
    }
    let fresh_folder: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.chat_folders (title,archived) VALUES ('Fresh',true) RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("new archived folder");
    let fresh_chat: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id,is_primary,archived) VALUES ($1,false,true) RETURNING id",
    ).bind(bot).fetch_one(&pool).await.expect("new archived chat");
    assert!(
        archive_stamp(&pool, "chat_folders", fresh_folder)
            .await
            .expect("folder date")
            > 0
    );
    assert!(
        archive_stamp(&pool, "session_records", fresh_chat)
            .await
            .expect("chat date")
            > 0
    );
    pool.close().await;
    database.drop_database().await;
}
