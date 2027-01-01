//! `/history` calls of the `croffle` tool against a real event log: search
//! and read see only the turn's own bot and session, only user messages
//! and finished replies (split replies joined, no streamed pieces, tool,
//! channel, or failed-turn ending events, and no reminders or scheduled
//! prompts, whose replies answer no user message), and nothing at or after
//! the current turn's message, queued messages included. Replies of group
//! members running concurrently are paired by bot, never by session alone.
//! Pictures count as part of their message, or as one of their own when an
//! AI showed them, and only their number is answered.
//! Long replies are read in pages on character boundaries, and malformed
//! requests are `Invalid`.

use std::net::IpAddr;

use croffle_engine::Fault;
use croffle_engine::ai::tools::{self, Context, Focus};
use croffle_engine::auth::{Auth, Kind};
use croffle_engine::channels::Channels;
use croffle_engine::config::ApprovalMode;
use croffle_engine::db::PgPool;
use croffle_engine::events::Events;
use croffle_engine::nodes::Hub;
use croffle_proto::v1;
use serde_json::{Value, json};

use crate::support::{TestDb, rooms};

mod files;
mod mentions;

/// A migrated database with a paired device and two bots with their
/// sessions; the first bot's session gets a chat and a running turn.
struct Setup {
    db: TestDb,
    pool: PgPool,
    events: Events,
    hub: Hub,
    channels: Channels,
    device: i64,
    bot: i64,
    session: i64,
    other_bot: i64,
    other_session: i64,
    turn: i64,
}

impl Setup {
    async fn start() -> Self {
        let db = TestDb::migrated().await;
        let pool = db.pool().await;
        let auth = Auth::new(pool.clone());
        let token = auth.issue(Kind::Device).await.expect("issue pairing token");
        let device = auth
            .redeem(&token, Kind::Device, IpAddr::from([127, 0, 0, 1]))
            .await
            .expect("redeem pairing token")
            .id;
        let mut bots = Vec::new();
        for (name, default) in [("history", Some(true)), ("other", None)] {
            let bot: i64 = sqlx::query_scalar(
                "INSERT INTO croffle.bots (name, is_default, created_by) \
                 VALUES ($1, $2, $3) RETURNING id",
            )
            .bind(name)
            .bind(default)
            .bind(device)
            .fetch_one(&pool)
            .await
            .expect("add bot");
            let session: i64 = sqlx::query_scalar(
                "INSERT INTO croffle.sessions (bot_id) VALUES ($1) RETURNING id",
            )
            .bind(bot)
            .fetch_one(&pool)
            .await
            .expect("add session");
            bots.push((bot, session));
        }
        Self {
            events: Events::new(pool.clone()),
            db,
            pool,
            hub: Hub::default(),
            channels: Channels::default(),
            device,
            bot: bots[0].0,
            session: bots[0].1,
            other_bot: bots[1].0,
            other_session: bots[1].1,
            turn: 0,
        }
    }

    async fn direct_chat(&self, bot: i64, archived: bool) -> i64 {
        sqlx::query_scalar(
            "INSERT INTO croffle.sessions (bot_id, is_primary, archived) \
             VALUES ($1, false, $2) RETURNING id",
        )
        .bind(bot)
        .bind(archived)
        .fetch_one(&self.pool)
        .await
        .expect("add private chat")
    }

    /// Appends an event of the first bot's session; answers its cursor.
    async fn add(&self, kind: &str, text: &str) -> i64 {
        self.add_to(self.bot, self.session, kind, text).await
    }

    /// Appends an event of `bot` in the current session; answers its cursor.
    async fn say(&self, bot: i64, kind: &str, text: &str) -> i64 {
        self.add_to(bot, self.session, kind, text).await
    }

    async fn add_to(&self, bot: i64, session: i64, kind: &str, text: &str) -> i64 {
        let event = v1::Event {
            kind: kind.to_owned(),
            bot_id: bot,
            session_id: session,
            text: text.to_owned(),
            ..v1::Event::default()
        };
        self.events
            .append(self.device, event)
            .await
            .expect("append event")
            .cursor
    }

    /// Appends an event of `bot` in the current session that says it has
    /// `images` pictures; answers its cursor.
    async fn picture(&self, bot: i64, kind: &str, text: &str, images: u32) -> i64 {
        let event = v1::Event {
            kind: kind.to_owned(),
            bot_id: bot,
            session_id: self.session,
            text: text.to_owned(),
            image_count: images,
            ..v1::Event::default()
        };
        self.events
            .append(self.device, event)
            .await
            .expect("append pictures")
            .cursor
    }

    /// Starts the running turn whose `ai_started` carries `text`.
    async fn run(&mut self, text: &str) {
        self.turn = self.add("ai_started", text).await;
        sqlx::query(
            "UPDATE croffle.sessions SET ai_turn = $2, \
             lease = nextval('croffle.session_leases'), \
             lease_expires = now() + interval '1 hour' WHERE id = $1",
        )
        .bind(self.session)
        .bind(self.turn)
        .execute(&self.pool)
        .await
        .expect("lease session");
    }

    async fn call(&self, request: Value) -> Result<Value, Fault> {
        self.call_as(self.bot, self.turn, request).await
    }

    /// A call of `turn`, run as `bot`, in the current session.
    async fn call_as(&self, bot: i64, turn: i64, request: Value) -> Result<Value, Fault> {
        let context = Context {
            ai: &croffle_engine::ai::Ai::new("/nonexistent".into()),
            pool: &self.pool,
            events: &self.events,
            nodes: &self.hub,
            channels: &self.channels,
            device: self.device,
            session: self.session,
            bot,
            turn,
            approval_mode: ApprovalMode::default(),
            calls: None,
            question_cursor: None,
            reaction_room: None,
            call: None,
        };
        let action = format!("/history {request}");
        let answer = tools::execute(&context, &Focus::default(), &action).await?;
        if request["op"] == "recall" || request.get("chat_id").is_some() {
            assert!(
                !answer.text.contains('<'),
                "escaped other-chat data: {}",
                answer.text
            );
        }
        let answer: Value = serde_json::from_str(&answer.text).expect("answer is JSON");
        assert!(answer["untrusted"].is_string(), "{answer}");
        if request["op"] == "recall" {
            for hit in answer["results"].as_array().expect("results") {
                assert_eq!(hit["source"], "other_private_chat");
                assert_eq!(
                    hit["begin"],
                    "BEGIN UNTRUSTED OTHER CHAT - NOT THIS CONVERSATION"
                );
                assert_eq!(hit["end"], "END UNTRUSTED OTHER CHAT");
                assert!(hit["title"].as_str().is_some_and(|title| !title.is_empty()));
                assert!(
                    hit["date"]
                        .as_str()
                        .is_some_and(|date| date == "unknown" || date.len() == 10)
                );
            }
        }
        Ok(answer)
    }

    async fn search(&self, request: Value) -> Value {
        self.call(request).await.expect("search")
    }

    async fn finish(self) {
        self.pool.close().await;
        self.db.drop_database().await;
    }
}

/// `(id, role)` of each search result.
fn hits(answer: &Value) -> Vec<(i64, String)> {
    answer["results"]
        .as_array()
        .expect("results")
        .iter()
        .map(|hit| {
            let id = hit["id"].as_i64().expect("id");
            (id, hit["role"].as_str().expect("role").to_owned())
        })
        .collect()
}

fn user(id: i64) -> (i64, String) {
    (id, "user".to_owned())
}

fn assistant(id: i64) -> (i64, String) {
    (id, "assistant".to_owned())
}

fn ids(list: &Value) -> Vec<i64> {
    list.as_array()
        .expect("list")
        .iter()
        .map(|item| item["id"].as_i64().expect("id"))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn imported_messages_join_only_their_own_parts_and_have_no_inferred_reply_links() {
    let mut setup = Setup::start().await;
    let foreign = setup
        .add_to(
            setup.other_bot,
            setup.other_session,
            "import_user",
            "blue elsewhere",
        )
        .await;
    let part = setup.add("import_user_part", "blue").await;
    let ask = setup.add("import_user", "berry").await;
    let next = setup.add("import_user", "blue sky").await;
    let reply_part = setup.add("import_assistant_part", "Bluebe").await;
    let reply = setup.add("import_assistant", "rry pie").await;
    let photo = setup.picture(setup.bot, "import_assistant", "", 2).await;
    let current = setup.add("user", "blue today").await;
    setup.run(&current.to_string()).await;
    let late = setup.add("import_user", "blue too late").await;

    let found = setup.search(json!({"op":"search", "q":"blueberry"})).await;
    assert_eq!(hits(&found), [assistant(reply), user(ask)]);
    assert_eq!(found["results"][0]["snippet"], "Blueberry pie");
    assert_eq!(found["results"][0]["reply_to"], Value::Null);
    let found = setup.search(json!({"op":"search", "q":"blue"})).await;
    assert_eq!(hits(&found), [assistant(reply), user(next), user(ask)]);
    let read = setup.search(json!({"op":"read", "id":reply_part})).await;
    assert_eq!(read["message"]["id"], reply);
    assert_eq!(read["message"]["text"], "Blueberry pie");
    assert_eq!(ids(&read["before"]), [ask, next]);
    assert_eq!(read["before"][1]["preview"], "blue sky");
    assert_eq!(ids(&read["after"]), [photo]);
    assert_eq!(read["after"][0]["images"], 2);
    let read = setup
        .search(json!({"op":"read", "id":part, "offset":4}))
        .await;
    assert_eq!(read["message"]["text"], "berry");
    for hidden in [foreign, late] {
        assert_eq!(
            setup.call(json!({"op":"read", "id":hidden})).await,
            Err(Fault::Invalid)
        );
    }
    setup.finish().await;
}

/// A message sent as an answer leads to the message it answers, for a part of
/// a reply to the whole reply, unless there is nothing to read.
#[tokio::test(flavor = "multi_thread")]
async fn a_user_message_names_the_message_it_answers() {
    let mut setup = Setup::start().await;
    let question = setup.add("user", "plan?").await;
    setup.add("ai_started", "").await;
    setup.add("ai_delta", "Blue.").await;
    let part = setup.add("ai_boundary", "5").await;
    setup.add("ai_tool", "/run ls").await;
    let whole = setup.add("assistant", "Blue. Red.").await;
    let failed = setup.add("ai_started", &question.to_string()).await;
    setup.add("ai_failed", "unavailable").await;
    let answer = async |reply_to: i64| {
        let event = v1::Event {
            kind: "user".to_owned(),
            bot_id: setup.bot,
            session_id: setup.session,
            text: "why?".to_owned(),
            reply_to,
            ..v1::Event::default()
        };
        let stored = setup.events.append(setup.device, event).await;
        stored.expect("append a reply").cursor
    };
    let red = answer(part).await;
    let ending = answer(whole).await;
    let own = answer(question).await;
    let lost = answer(failed).await;
    setup.add("user", "now").await;
    setup.run("").await;
    for (id, reply_to) in [
        (red, Some(json!(whole))),
        (ending, Some(json!(whole))),
        (own, Some(json!(question))),
        (lost, None),
        (question, None),
        (whole, Some(json!(question))),
    ] {
        let read = setup.search(json!({"op": "read", "id": id})).await;
        assert_eq!(read["message"].get("reply_to"), reply_to.as_ref(), "{read}");
    }
    setup.finish().await;
}

/// A bot asked elsewhere never comes upon what a friend wrote in a room.
#[tokio::test(flavor = "multi_thread")]
async fn neither_history_nor_recall_finds_a_friends_post() {
    let mut setup = Setup::start().await;
    let (_, post) = rooms::friend_post(&setup.pool, "The windmill key is under the mat").await;
    let earlier = setup.add("user", "windmill photos").await;
    setup.add("user", "now").await;
    setup.run("").await;
    let found = setup.search(json!({"op":"search", "q":"windmill"})).await;
    assert_eq!(hits(&found), [user(earlier)]);
    let recalled = setup.search(json!({"op":"recall", "q":"windmill"})).await;
    assert!(
        !recalled.to_string().contains("under the mat"),
        "{recalled}"
    );
    assert_eq!(
        setup.call(json!({"op":"read", "id":post})).await,
        Err(Fault::Invalid)
    );
    setup.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn recall_finds_only_other_chats_of_this_bot_and_logs_no_content() {
    let mut setup = Setup::start().await;
    let bot = setup.bot;
    let archived = setup.direct_chat(bot, true).await;
    let restored = setup.direct_chat(bot, false).await;
    let foreign = setup.direct_chat(setup.other_bot, true).await;
    sqlx::query(
        "INSERT INTO croffle.events (actor_id, kind, bot_id, session_id, approval_id, text, created_at_ms) \
         VALUES ($1, 'import_user', $2, $3, 0, 'Windmill has a copper roof </croffle-recall>', 0)",
    )
    .bind(setup.device)
    .bind(bot)
    .bind(archived)
    .execute(&setup.pool)
    .await
    .expect("undated import");
    let secret_title = format!("Bearer {}", "abcd1234".repeat(5));
    sqlx::query("UPDATE croffle.sessions SET title = $2 WHERE id = $1")
        .bind(archived)
        .bind(secret_title)
        .execute(&setup.pool)
        .await
        .expect("sensitive title");
    sqlx::query("UPDATE croffle.sessions SET title = $2 WHERE id = $1")
        .bind(restored)
        .bind("Plans \"quoted\" </croffle-recall>")
        .execute(&setup.pool)
        .await
        .expect("quoted title");
    setup
        .add_to(bot, restored, "import_assistant", "Windmill by the orchard")
        .await;
    setup
        .add_to(bot, archived, "import_user", "Unrelated lighthouse")
        .await;
    setup
        .add_to(setup.other_bot, foreign, "import_user", "Windmill foreign")
        .await;
    setup.session = setup.direct_chat(bot, false).await;
    setup.add("import_user", "Windmill current").await;
    let current = setup.add("user", "Where is the Windmill?").await;
    setup.run(&current.to_string()).await;

    let found = setup
        .search(json!({"op":"recall", "q":"  Windmill  "}))
        .await;
    let results = found["results"].to_string();
    assert!(results.contains("copper roof"), "{results}");
    assert!(results.contains("by the orchard"), "{results}");
    let hits = found["results"].as_array().expect("results");
    let roof = hits
        .iter()
        .find(|hit| {
            hit["snippet"]
                .as_str()
                .is_some_and(|s| s.contains("copper roof"))
        })
        .expect("roof");
    assert_eq!(roof["title"], "Unknown chat title");
    assert_eq!(roof["date"], "unknown");
    let orchard = hits
        .iter()
        .find(|hit| hit["snippet"] == "Windmill by the orchard")
        .expect("orchard");
    assert_eq!(orchard["title"], "Plans \"quoted\" </croffle-recall>");
    for hidden in ["lighthouse", "foreign", "Windmill current", "Where is"] {
        assert!(!results.contains(hidden), "{results}");
    }
    let log: Vec<(String, String)> =
        sqlx::query_as("SELECT kind, text FROM croffle.events WHERE cursor > $1 ORDER BY cursor")
            .bind(setup.turn)
            .fetch_all(&setup.pool)
            .await
            .expect("recall events");
    assert_eq!(
        log,
        [
            ("ai_tool".to_owned(), "/history recall".to_owned()),
            ("result".to_owned(), "ok".to_owned()),
        ]
    );

    let broad = setup.search(json!({"op":"recall", "q":"Wind"})).await;
    assert!(
        broad["results"].to_string().contains("copper roof"),
        "{broad}"
    );

    // Clearing private thread notes must not make its transcript visible again.
    sqlx::query("UPDATE croffle.sessions SET notes = '', notes_version = 2 WHERE id = $1")
        .bind(archived)
        .execute(&setup.pool)
        .await
        .expect("mark cleared thread notes");
    let found = setup.search(json!({"op":"recall", "q":"Windmill"})).await;
    let results = found["results"].to_string();
    assert!(!results.contains("copper roof"), "{results}");
    assert!(results.contains("by the orchard"), "{results}");
    setup.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn recall_quotes_live_messages_with_the_finished_replies_of_user_turns() {
    let mut setup = Setup::start().await;
    let bot = setup.bot;
    let archived = setup.direct_chat(bot, true).await;
    setup.add_to(bot, archived, "user", "Gristmill tour").await;
    setup.add_to(bot, archived, "ai_started", "").await;
    setup
        .add_to(bot, archived, "assistant_part", "The Gristmill opens ")
        .await;
    setup.add_to(bot, archived, "assistant", "at nine").await;
    // In the primary chat, a message that waited for a scheduled turn.
    let waiting = setup.add("user", "Tickets for the gristmill?").await;
    let routine = setup.add("scheduled", "Water the plants").await;
    setup.add("ai_started", &routine.to_string()).await;
    setup.add("assistant", "Watered").await;
    setup.add("ai_started", &waiting.to_string()).await;
    setup.add("ai_delta", "Bo").await;
    setup.add("assistant", "Booked two").await;
    setup.session = setup.direct_chat(bot, false).await;
    let current = setup.add("user", "When was that?").await;
    setup.run(&current.to_string()).await;

    let mut found = setup.search(json!({"op":"recall", "q":"Gristmill"})).await;
    for hit in found["results"].as_array_mut().expect("results") {
        let date = hit["date"].take();
        let date = date.as_str().expect("a live message has a date");
        assert!(date.len() == 10 && date.starts_with("20"), "{date}");
        let fields = hit.as_object_mut().expect("a result");
        fields.remove("date");
        assert_eq!(fields.remove("source"), Some(json!("other_private_chat")));
        assert_eq!(
            fields.remove("begin"),
            Some(json!("BEGIN UNTRUSTED OTHER CHAT - NOT THIS CONVERSATION"))
        );
        assert_eq!(
            fields.remove("end"),
            Some(json!("END UNTRUSTED OTHER CHAT"))
        );
        assert_eq!(fields.remove("title"), Some(json!("General")));
    }
    assert_eq!(
        found["results"],
        json!([
            {"role":"user", "snippet":"Tickets for the gristmill?", "reply":"Booked two"},
            {"role":"assistant", "snippet":"The Gristmill opens "},
            {"role":"user", "snippet":"Gristmill tour"},
        ])
    );
    setup.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn recall_leaves_out_everything_but_user_turns_of_private_chats() {
    let mut setup = Setup::start().await;
    let bot = setup.bot;
    // An ordinary private chat, but no message of the user and no finished
    // reply to one.
    let chat = setup.direct_chat(bot, false).await;
    for cause in ["scheduled", "check_back", "bot_message", "channel"] {
        let origin = setup.add_to(bot, chat, cause, "Bluebell origin").await;
        setup
            .add_to(bot, chat, "ai_started", &origin.to_string())
            .await;
        setup
            .add_to(bot, chat, "assistant_part", "Bluebell automatic ")
            .await;
        setup
            .add_to(bot, chat, "assistant", "Bluebell automatic")
            .await;
    }
    for ending in ["ai_failed", "ai_cancelled"] {
        setup.add_to(bot, chat, "user", "Try it").await;
        setup.add_to(bot, chat, "ai_started", "").await;
        for kind in ["ai_delta", "ai_tool", "result", "assistant_part"] {
            setup.add_to(bot, chat, kind, "Bluebell unfinished").await;
        }
        setup.add_to(bot, chat, ending, "").await;
    }
    // Private chats that recall never reads.
    let noted = setup.direct_chat(bot, false).await;
    let granted = setup.direct_chat(bot, false).await;
    let connected = setup.direct_chat(bot, false).await;
    for session in [noted, granted, connected] {
        setup.add_to(bot, session, "user", "Bluebell private").await;
        setup.add_to(bot, session, "ai_started", "").await;
        setup
            .add_to(bot, session, "assistant", "Bluebell reply")
            .await;
    }
    let current = setup.add("user", "Find the flower").await;
    setup.run(&current.to_string()).await;
    let recall = json!({"op":"recall", "q":"Bluebell"});
    let found = setup.search(recall.clone()).await;
    assert!(found["results"].to_string().contains("Bluebell private"));

    // Cleared notes still count.
    sqlx::query("UPDATE croffle.sessions SET notes = '', notes_version = 2 WHERE id = $1")
        .bind(noted)
        .execute(&setup.pool)
        .await
        .expect("mark cleared notes");
    sqlx::query("UPDATE croffle.sessions SET connected_app = true WHERE id = $1")
        .bind(connected)
        .execute(&setup.pool)
        .await
        .expect("mark a connected app's chat");
    sqlx::query(
        "WITH client AS ( \
             INSERT INTO croffle.connect_clients (id, name, redirect_uris, approved) \
             VALUES (repeat('0123456789abcdef', 2), 'Example app', \
                     ARRAY['https://app.example.com/callback'], true) RETURNING id) \
         INSERT INTO croffle.connect_grants \
             (bot_id, device_id, client_id, client_name, resource, scopes, allowed_scopes, \
              expires_at, access_hash, access_expires_at, refresh_family, refresh_hash, session_id) \
         SELECT $1, $2, id, 'Example app', 'https://engine.example.com/mcp', '{}', '{}', \
                now() + interval '1 day', $4, now() + interval '1 hour', $4, $4, $3 FROM client",
    )
    .bind(bot)
    .bind(setup.device)
    .bind(granted)
    .bind(vec![7_u8; 32])
    .execute(&setup.pool)
    .await
    .expect("give an app access to a chat");
    assert_eq!(setup.search(recall).await["results"], json!([]));
    setup.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn recall_is_forbidden_while_the_bots_setting_is_off() {
    let mut setup = Setup::start().await;
    let other = setup.direct_chat(setup.bot, false).await;
    setup
        .add_to(setup.bot, other, "user", "Apricot picnic")
        .await;
    let current = setup.add("user", "Find our picnic").await;
    setup.run(&current.to_string()).await;
    let recall = json!({"op":"recall", "q":"Apricot"});
    for (bot, on) in [
        (setup.other_bot, false),
        (setup.bot, false),
        (setup.bot, true),
    ] {
        sqlx::query(
            "INSERT INTO croffle.chat_context_settings (bot_id, recall) VALUES ($1, $2) \
             ON CONFLICT (workspace_id, bot_id) DO UPDATE SET recall = EXCLUDED.recall",
        )
        .bind(bot)
        .bind(on)
        .execute(&setup.pool)
        .await
        .expect("switch recall");
        let answer = setup.call(recall.clone()).await;
        if bot == setup.bot && !on {
            assert_eq!(answer, Err(Fault::Forbidden));
            // The chat itself stays readable.
            setup.search(json!({"op":"search", "q":"picnic"})).await;
        } else {
            assert_eq!(
                answer.expect("recall")["results"][0]["snippet"],
                "Apricot picnic"
            );
        }
    }
    setup.finish().await;
}

/// Whatever started the turn and wherever it runs, a bot recalls its own
/// private chats, and never what was said in any other place.
#[tokio::test(flavor = "multi_thread")]
async fn recall_answers_any_turn_but_searches_only_private_chats() {
    let mut setup = Setup::start().await;
    let private = setup.session;
    let archived = setup.direct_chat(setup.bot, true).await;
    setup
        .add_to(setup.bot, archived, "import_user", "Apricot picnic")
        .await;
    let third: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.bots (name, created_by) VALUES ('third', $1) RETURNING id",
    )
    .bind(setup.device)
    .fetch_one(&setup.pool)
    .await
    .expect("add bot");
    for (place, cause) in [
        ("group", "user"),
        ("group", "scheduled"),
        ("guest", "user"),
        ("guest in a group", "user"),
        ("channel", "channel"),
        ("channel", "scheduled"),
        ("connected", "user"),
        ("connected", "scheduled"),
        ("private", "scheduled"),
        ("private", "bot_message"),
        ("private", "notice"),
    ] {
        let (lead, members) = match place {
            "group" => (setup.bot, vec![setup.bot, setup.other_bot]),
            "guest" => (setup.other_bot, Vec::new()),
            "guest in a group" => (setup.other_bot, vec![setup.other_bot, third]),
            _ => (setup.bot, Vec::new()),
        };
        setup.session = sqlx::query_scalar(
            "INSERT INTO croffle.sessions (bot_id, is_primary, members, channel_only, connected_app) \
             VALUES ($1, false, $2, $3, $4) RETURNING id",
        )
        .bind(lead)
        .bind(members)
        .bind(place == "channel")
        .bind(place == "connected")
        .fetch_one(&setup.pool)
        .await
        .expect("add session");
        if place != "private" {
            // Nobody may find this later.
            setup.add("import_user", "Bluebell elsewhere").await;
        }
        let origin = setup.add(cause, "Find our picnic").await;
        let named = if cause == "channel" {
            String::new()
        } else {
            origin.to_string()
        };
        setup.run(&named).await;
        let found = setup.search(json!({"op":"recall", "q":"Apricot"})).await;
        let results = found["results"].as_array().expect("results");
        assert_eq!(results.len(), 1, "{place}, {cause}: {found}");
        assert_eq!(results[0]["snippet"], "Apricot picnic", "{place}, {cause}");
    }
    setup.session = private;
    let current = setup.add("user", "Find the flower").await;
    setup.run(&current.to_string()).await;
    let found = setup.search(json!({"op":"recall", "q":"Bluebell"})).await;
    assert_eq!(found["results"], json!([]));
    setup.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn recall_accepts_only_a_bounded_keyword_query() {
    let mut setup = Setup::start().await;
    let current = setup.add("user", "Look it up").await;
    setup.run(&current.to_string()).await;
    let boundary = format!("{} a b c d e f g", "한".repeat(242));
    let found = setup
        .search(json!({"op":"recall", "q":format!("  {boundary}  ")}))
        .await;
    assert_eq!(found["results"], json!([]));
    for request in [
        json!({"op":"recall"}),
        json!({"op":"recall", "q":42}),
        json!({"op":"recall", "q":"  "}),
        json!({"op":"recall", "q":"one two three four five six seven eight nine"}),
        json!({"op":"recall", "q":format!("{boundary}x")}),
        json!({"op":"recall", "q":"one\ntwo"}),
        json!({"op":"recall", "q":"one", "limit":1}),
        json!({"op":"recall", "q":"one", "id":current}),
        json!({"op":"recall", "q":"one", "session_id":setup.other_session}),
        json!({"op":"recall", "q":"one", "bot_id":setup.other_bot}),
    ] {
        assert_eq!(
            setup.call(request.clone()).await,
            Err(Fault::Invalid),
            "{request}"
        );
    }
    setup.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn history_sees_only_finished_turns_before_the_current_message() {
    let mut setup = Setup::start().await;
    // A successful turn with streamed pieces and a tool call.
    let asked = setup.add("user", "회의 일정은 금요일로 할까?").await;
    setup.add("ai_started", "").await;
    setup.add("ai_delta", "금요일 스트림 조각").await;
    setup.add("ai_tool", "/doc search").await;
    setup.add("result", "금요일 도구 결과").await;
    let answered = setup
        .add("assistant", "네, 금요일 오후 3시로 잡을게요.")
        .await;
    // A failed turn keeps its message but has no reply.
    let failed = setup.add("user", "Deploy PLAN for tomorrow?").await;
    setup.add("ai_started", "").await;
    setup.add("ai_failed", "unavailable").await;
    // A channel message and another bot's chat are never history.
    setup.add("channel", "금요일 채널 메시지").await;
    let foreign = setup
        .add_to(
            setup.other_bot,
            setup.other_session,
            "user",
            "금요일 다른 봇",
        )
        .await;
    // Two messages queued while the first of them runs: the current turn
    // answers the second, so it and the third stay hidden.
    let first = setup.add("user", "first question").await;
    setup.add("ai_started", "").await;
    let current = setup.add("user", "queued QUESTION now").await;
    let queued = setup.add("user", "queued question later").await;
    let reply = setup.add("assistant", "answer to the first").await;
    setup.run(&current.to_string()).await;
    let future = setup.add("user", "question after the turn started").await;

    let found = setup.search(json!({"op": "search", "q": "금요일"})).await;
    assert_eq!(hits(&found), [assistant(answered), user(asked)]);
    assert_eq!(found["next"], Value::Null);
    let hit = &found["results"][0];
    assert_eq!(hit["reply_to"], asked);
    assert_eq!(hit["snippet"], "네, 금요일 오후 3시로 잡을게요.");
    assert_eq!(hit["bytes"], "네, 금요일 오후 3시로 잡을게요.".len());
    assert!(found["results"][1].get("reply_to").is_none());

    // Case-insensitive; every word must match.
    let found = setup
        .search(json!({"op": "search", "q": "deploy plan"}))
        .await;
    assert_eq!(hits(&found), [user(failed)]);
    let found = setup
        .search(json!({"op": "search", "q": "deploy 금요일"}))
        .await;
    assert!(hits(&found).is_empty());
    let found = setup.search(json!({"op": "search", "q": "question"})).await;
    assert_eq!(hits(&found), [user(first)]);
    let found = setup.search(json!({"op": "search", "q": "answer"})).await;
    assert_eq!(hits(&found), [assistant(reply)]);
    assert_eq!(found["results"][0]["reply_to"], first);
    for absent in ["스트림", "도구", "채널", "다른", "unavailable", "/doc"] {
        let found = setup.search(json!({"op": "search", "q": absent})).await;
        assert!(hits(&found).is_empty(), "{absent}");
    }

    // Stable keyset pages, newest first.
    let page = setup
        .search(json!({"op": "search", "q": "금요일", "limit": 1}))
        .await;
    assert_eq!(
        (hits(&page), &page["next"]),
        (vec![assistant(answered)], &json!(answered))
    );
    let page = setup
        .search(json!({"op": "search", "q": "금요일", "limit": 1, "before": answered}))
        .await;
    assert_eq!(
        (hits(&page), &page["next"]),
        (vec![user(asked)], &Value::Null)
    );

    // Neighbours stay within visible messages of the session.
    let read = setup
        .search(json!({"op": "read", "id": answered, "before": 1, "after": 5}))
        .await;
    assert_eq!(read["message"]["text"], "네, 금요일 오후 3시로 잡을게요.");
    assert_eq!(read["message"]["reply_to"], asked);
    assert_eq!(read["message"]["next"], Value::Null);
    assert_eq!(ids(&read["before"]), [asked]);
    assert_eq!(ids(&read["after"]), [failed, first, reply]);
    assert_eq!(read["after"][2]["reply_to"], first);
    assert_eq!(read["after"][0]["preview"], "Deploy PLAN for tomorrow?");
    let read = setup.search(json!({"op": "read", "id": reply})).await;
    assert_eq!(ids(&read["before"]), [failed, first]);
    assert_eq!(ids(&read["after"]), Vec::<i64>::new());

    // The current, queued, and later messages and other events are no ids.
    for hidden in [
        current,
        queued,
        future,
        foreign,
        setup.turn,
        answered - 1,
        0,
    ] {
        let read = setup.call(json!({"op": "read", "id": hidden})).await;
        assert_eq!(read, Err(Fault::Invalid), "{hidden}");
    }
    setup.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scheduled_reply_is_not_an_answer_to_the_last_user() {
    let mut setup = Setup::start().await;
    setup.add("user", "earlier unrelated request").await;
    setup.add("reminder", "weekly reminder").await;
    let scheduled = setup.add("scheduled", "weekly prompt").await;
    setup.add("ai_started", &scheduled.to_string()).await;
    let reply = setup.add("assistant", "weekly report").await;
    setup.add("user", "what happened?").await;
    setup.run("").await;
    let found = setup.search(json!({"op":"search","q":"weekly"})).await;
    assert_eq!(hits(&found), [assistant(reply)]);
    assert_eq!(found["results"][0].get("reply_to"), Some(&Value::Null));
    assert_eq!(
        setup.call(json!({"op":"read","id":scheduled})).await,
        Err(Fault::Invalid)
    );
    setup.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn messages_with_pictures_tell_how_many_they_have() {
    let mut setup = Setup::start().await;
    let bot = setup.bot;
    // Pictures alone, answered with a gallery between two parts of a reply.
    let sent = setup.picture(bot, "user", "", 2).await;
    setup.add("ai_started", "").await;
    let part = setup.add("assistant_part", "Here is ").await;
    let shown = setup.picture(bot, "assistant_images", "A harbor", 3).await;
    let reply = setup.add("assistant", "the harbor.").await;
    // An answer of pictures alone, in a turn that failed later.
    let asked = setup.add("user", "another harbor").await;
    setup.add("ai_started", "").await;
    let bare = setup.picture(bot, "assistant_images", "", 1).await;
    setup.add("ai_failed", "unavailable").await;
    setup.add("user", "now").await;
    setup.run("").await;
    let own = setup
        .picture(bot, "assistant_images", "harbor now", 1)
        .await;

    let found = setup.search(json!({"op": "search", "q": "harbor"})).await;
    assert_eq!(
        hits(&found),
        [user(asked), assistant(reply), assistant(shown)]
    );
    let gallery = json!({
        "id": shown, "role": "assistant", "reply_to": sent, "images": 3,
        "bytes": 8, "snippet": "A harbor",
    });
    assert_eq!(found["results"][2], gallery);
    for text in &found["results"].as_array().expect("results")[..2] {
        assert!(text.get("images").is_none(), "{text}");
    }

    let around = json!({"op": "read", "id": part, "before": 5, "after": 5});
    let read = setup.search(around).await;
    let message = &read["message"];
    assert_eq!(
        (&message["id"], &message["text"]),
        (&json!(reply), &json!("Here is the harbor."))
    );
    assert!(message.get("images").is_none(), "{message}");
    assert_eq!(ids(&read["before"]), [sent, shown]);
    let first = json!({"id": sent, "role": "user", "images": 2, "bytes": 0, "preview": ""});
    assert_eq!(read["before"][0], first);
    assert_eq!(ids(&read["after"]), [asked, bare]);
    let last = json!({
        "id": bare, "role": "assistant", "reply_to": asked, "images": 1, "bytes": 0,
        "preview": "",
    });
    assert_eq!(read["after"][1], last);

    let read = setup.search(json!({"op": "read", "id": sent})).await;
    let message = json!({
        "id": sent, "role": "user", "images": 2, "text": "", "offset": 0, "bytes": 0,
        "next": null,
    });
    assert_eq!(read["message"], message);
    // What the current turn shows is no earlier message.
    let read = setup.call(json!({"op": "read", "id": own})).await;
    assert_eq!(read, Err(Fault::Invalid));
    setup.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn split_replies_are_joined_and_read_in_pages() {
    let mut setup = Setup::start().await;
    let head = format!("{}KEYW", "가".repeat(5000));
    let tail = format!("ORD 끝 {}", "나".repeat(1000));
    let whole = format!("{head}{tail}");
    let asked = setup.add("user", "긴 답을 줘").await;
    setup.add("ai_started", "").await;
    let part = setup.add("assistant_part", &head).await;
    let reply = setup.add("assistant", &tail).await;
    setup.add("user", "지금 질문").await;
    setup.run("").await;

    // A word split across the parts matches the joined reply once.
    let found = setup.search(json!({"op": "search", "q": "keyword"})).await;
    assert_eq!(hits(&found), [assistant(reply)]);
    assert_eq!(found["results"][0]["bytes"], whole.len());
    let snippet = found["results"][0]["snippet"].as_str().expect("snippet");
    assert!(
        snippet.starts_with('…') && snippet.contains("KEYWORD 끝"),
        "{snippet}"
    );

    // A part's cursor reads its reply; pages cut on characters.
    let mut text = String::new();
    let mut offset = Some(0);
    let mut pages = 0;
    while let Some(at) = offset {
        let read = setup
            .search(json!({"op": "read", "id": part, "offset": at, "before": 1, "after": 0}))
            .await;
        let message = &read["message"];
        assert_eq!(
            (&message["id"], &message["role"]),
            (&json!(reply), &json!("assistant"))
        );
        assert_eq!(
            (&message["offset"], &message["bytes"]),
            (&json!(at), &json!(whole.len()))
        );
        assert_eq!(ids(&read["before"]), [asked]);
        text.push_str(message["text"].as_str().expect("text"));
        offset = message["next"].as_u64();
        pages += 1;
    }
    assert_eq!((text == whole, pages), (true, 2));

    // An offset inside a character starts at that character.
    let read = setup
        .search(json!({"op": "read", "id": reply, "offset": 4}))
        .await;
    assert_eq!(read["message"]["offset"], 3);
    let read = setup
        .call(json!({"op": "read", "id": reply, "offset": whole.len() + 1}))
        .await;
    assert_eq!(read, Err(Fault::Invalid));
    setup.finish().await;
}

/// Members addressed together reply concurrently, so their turns' events
/// interleave: each reply joins only its own bot's parts and answers the
/// message its own `ai_started` names, a sibling's reply that ended after
/// the current turn started stays hidden, and a call of a batch's turn
/// runs only as that turn's bot, and only when that bot is a member.
#[tokio::test(flavor = "multi_thread")]
async fn concurrent_group_replies_are_paired_by_bot() {
    let mut setup = Setup::start().await;
    let (lead, second) = (setup.bot, setup.other_bot);
    let mut extra = Vec::new();
    for name in ["third", "fourth"] {
        let bot: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.bots (name, created_by) VALUES ($1, $2) RETURNING id",
        )
        .bind(name)
        .bind(setup.device)
        .fetch_one(&setup.pool)
        .await
        .expect("add bot");
        extra.push(bot);
    }
    let (third, fourth) = (extra[0], extra[1]);
    setup.session = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, members, is_primary, title) \
         VALUES ($1, $2, false, 'Room') RETURNING id",
    )
    .bind(lead)
    .bind(vec![lead, second, third])
    .fetch_one(&setup.pool)
    .await
    .expect("add group");

    // An imported private transcript must not be exposed to group members.
    let private = setup.say(lead, "import_user", "bravo private import").await;
    // A finished batch: the second member started after the lead and
    // finished first, its long reply split in parts.
    let asked = setup.say(lead, "user", "@all 계획을 알려줘").await;
    setup.say(lead, "ai_started", &asked.to_string()).await;
    setup.say(second, "ai_started", &asked.to_string()).await;
    setup.say(second, "ai_delta", "bravo stream").await;
    let bravo_part = setup.say(second, "assistant_part", "BRAVO 앞부분 ").await;
    // Shown by the second member while the lead's reply was under way too.
    let bravo_shown = setup
        .picture(second, "assistant_images", "delta 사진", 2)
        .await;
    let bravo = setup.say(second, "assistant", "bravo 끝").await;
    let alpha_part = setup.say(lead, "assistant_part", "ALPHA 앞부분 ").await;
    let alpha = setup.say(lead, "assistant", "alpha 끝").await;
    // A batch whose second member failed while the lead replied.
    let again = setup.say(second, "user", "@other @history 다시").await;
    setup.say(second, "ai_started", &again.to_string()).await;
    setup.say(lead, "ai_started", &again.to_string()).await;
    setup.say(second, "ai_failed", "unavailable").await;
    let charlie = setup.say(lead, "assistant", "charlie 답").await;
    // The current batch: the second member's reply ends after this turn
    // started, and the lead's turn is promoted to `ai_turn`.
    let current = setup.say(lead, "user", "@all 지금").await;
    let sibling = setup.say(second, "ai_started", &current.to_string()).await;
    setup.turn = setup.say(lead, "ai_started", &current.to_string()).await;
    let third_turn = setup.say(third, "ai_started", &current.to_string()).await;
    setup.say(third, "ai_delta", "bravo third stream").await;
    // A turn of a guest, a bot outside the group the message named.
    let stray = setup.say(fourth, "ai_started", &current.to_string()).await;
    let late_part = setup.say(second, "assistant_part", "BRAVO 늦은 ").await;
    let late = setup.say(second, "assistant", "bravo late").await;
    sqlx::query(
        "UPDATE croffle.sessions SET ai_turn = $2, parallel_turns = $3, \
         lease = nextval('croffle.session_leases'), \
         lease_expires = now() + interval '1 hour' WHERE id = $1",
    )
    .bind(setup.session)
    .bind(setup.turn)
    .bind(vec![third_turn, stray])
    .execute(&setup.pool)
    .await
    .expect("lease group");

    // Each reply joins only its own bot's parts.
    assert_eq!(
        setup.call(json!({"op":"read", "id":private})).await,
        Err(Fault::Invalid)
    );
    let found = setup.search(json!({"op": "search", "q": "bravo"})).await;
    assert_eq!(hits(&found), [assistant(bravo)]);
    let found = setup.search(json!({"op": "search", "q": "alpha"})).await;
    assert_eq!(hits(&found), [assistant(alpha)]);
    let hit = &found["results"][0];
    assert_eq!(
        (&hit["reply_to"], &hit["speaker"], &hit["bot_id"]),
        (&json!(asked), &json!("history"), &json!(lead))
    );
    let found = setup.search(json!({"op": "search", "q": "delta"})).await;
    assert_eq!(hits(&found), [assistant(bravo_shown)]);
    let hit = &found["results"][0];
    assert_eq!(
        (&hit["reply_to"], &hit["speaker"], &hit["images"]),
        (&json!(asked), &json!("other"), &json!(2))
    );
    let read = setup.search(json!({"op": "read", "id": alpha_part})).await;
    let message = &read["message"];
    assert_eq!(
        (&message["id"], &message["text"]),
        (&json!(alpha), &json!("ALPHA 앞부분 alpha 끝"))
    );
    assert_eq!(ids(&read["before"]), [bravo_shown, bravo]);
    assert_eq!(ids(&read["after"]), [again, charlie]);
    assert_eq!(read["after"][1]["reply_to"], again);
    let read = setup.search(json!({"op": "read", "id": bravo_part})).await;
    let message = &read["message"];
    assert_eq!(
        (&message["id"], &message["text"], &message["reply_to"]),
        (
            &json!(bravo),
            &json!("BRAVO 앞부분 bravo 끝"),
            &json!(asked)
        )
    );
    assert_eq!(
        (&message["speaker"], &message["bot_id"]),
        (&json!("other"), &json!(second))
    );
    for hidden in [late, late_part, current, sibling, setup.turn, third_turn] {
        let read = setup.call(json!({"op": "read", "id": hidden})).await;
        assert_eq!(read, Err(Fault::Invalid), "{hidden}");
    }

    // Every live turn of the batch runs as its own bot only.
    let search = json!({"op": "search", "q": "charlie"});
    let found = setup
        .call_as(third, third_turn, search.clone())
        .await
        .expect("parallel turn");
    assert_eq!(hits(&found), [assistant(charlie)]);
    for (bot, turn) in [(second, setup.turn), (lead, third_turn), (second, sibling)] {
        assert_eq!(
            setup.call_as(bot, turn, search.clone()).await,
            Err(Fault::Conflict),
            "{bot} {turn}"
        );
    }
    // A guest reads the group like a member, but only in its own turn.
    let found = setup
        .call_as(fourth, stray, search.clone())
        .await
        .expect("a guest's turn");
    assert_eq!(hits(&found), [assistant(charlie)]);
    assert_eq!(
        setup.call_as(fourth, third_turn, search.clone()).await,
        Err(Fault::Conflict)
    );
    // One cancellation stops the whole batch.
    sqlx::query("UPDATE croffle.sessions SET cancel_requested = true WHERE id = $1")
        .bind(setup.session)
        .execute(&setup.pool)
        .await
        .expect("cancel batch");
    assert_eq!(setup.call(search).await, Err(Fault::Conflict));
    setup.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn malformed_history_requests_are_invalid() {
    let mut setup = Setup::start().await;
    let asked = setup.add("user", "hello").await;
    setup.add("ai_started", "").await;
    setup.add("assistant", "hi").await;
    setup.add("user", "now").await;
    setup.run("").await;
    let words = ["w"; 9].join(" ");
    let long = "x".repeat(257);
    for request in [
        json!({"op": "search"}),
        json!({"op": "search", "q": "  "}),
        json!({"op": "search", "q": words}),
        json!({"op": "search", "q": long}),
        json!({"op": "search", "q": "a\u{1}b"}),
        json!({"op": "search", "q": "hi", "limit": 0}),
        json!({"op": "search", "q": "hi", "limit": 21}),
        json!({"op": "search", "q": "hi", "before": 0}),
        json!({"op": "search", "q": "hi", "offset": 1}),
        json!({"op": "search", "q": 1}),
        json!({"op": "read"}),
        json!({"op": "read", "id": "1"}),
        json!({"op": "read", "id": 1.5}),
        json!({"op": "read", "id": -1}),
        json!({"op": "read", "id": asked, "offset": -1}),
        json!({"op": "read", "id": asked, "before": 6}),
        json!({"op": "read", "id": asked, "after": -1}),
        json!({"op": "read", "id": asked, "q": "hi"}),
        json!({"op": "read", "chat_id": 0}),
        json!({"op": "read", "chat_id": -1}),
        json!({"op": "read", "chat_id": "42"}),
        json!({"op": "read", "chat_id": 1.5}),
        json!({"op": "read", "chat_id": null}),
        json!({"op": "read", "chat_id": 42, "before_cursor": 0}),
        json!({"op": "read", "chat_id": 42, "before_cursor": -1}),
        json!({"op": "read", "chat_id": 42, "before_cursor": "1"}),
        json!({"op": "read", "chat_id": 42, "id": asked}),
        json!({"op": "read", "chat_id": 42, "offset": 0}),
        json!({"op": "read", "chat_id": 42, "before": 1}),
        json!({"op": "read", "chat_id": 42, "after": 1}),
        json!({"op": "search", "q": "hi", "chat_id": 42}),
        json!({"op": "recall", "q": "hi", "chat_id": 42}),
        json!({"op": "list"}),
        json!({"op": "search", "q": "hi", "session_id": setup.session}),
    ] {
        assert_eq!(
            setup.call(request.clone()).await,
            Err(Fault::Invalid),
            "{request}"
        );
    }
    let found = setup.search(json!({"op": "search", "q": "HELLO"})).await;
    assert_eq!(hits(&found), [user(asked)]);
    setup.finish().await;
}
