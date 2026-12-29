use std::net::IpAddr;

use axum::body::{Body, to_bytes};
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE};

use super::*;
use crate::auth::{Auth, Kind};
use crate::channels::testing::Database;

fn prompt() -> Value {
    json!({"title": "Report", "questions": [
        {"id": "format", "type": "single_select", "title": "Which format?", "options": [
            {"id": "a", "label": "PDF"}, {"id": "b", "label": "Sheet"}]},
        {"id": "order", "type": "ranking", "title": "Order?", "options": [
            {"id": "a", "label": "Cost"}, {"id": "b", "label": "Time"}]},
        {"id": "bot", "type": "entity_select", "entity": "bot", "title": "Who?", "options": [
            {"id": "7", "label": "Dasol"}]},
        {"id": "far", "type": "number", "unit": "km", "title": "How far?"},
        {"id": "note", "type": "text", "title": "Anything else?"},
        {"id": "data", "type": "file", "title": "Data?"},
    ]})
}

/// What is kept of `answer` to the question `id` of [`prompt`].
fn kept(id: &str, answer: &Value) -> Result<Value, Fault> {
    let prompt = prompt();
    let questions = prompt["questions"].as_array().expect("questions");
    let question = questions.iter().find(|question| question["id"] == id);
    words(question.expect("a question"), answer)
}

fn ids(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|&id| id.to_owned()).collect()
}

#[test]
fn an_answer_is_kept_in_words() {
    for (id, answer, expected) in [
        ("format", json!({"option": "a"}), json!("PDF")),
        ("format", json!({"other": "Slides"}), json!("Slides")),
        (
            "order",
            json!({"options": ["b", "a"]}),
            json!(["Time", "Cost"]),
        ),
        ("bot", json!({"option": "7"}), json!("Dasol (bot 7)")),
        ("far", json!({"value": 5}), json!("5 km")),
        ("note", json!({"value": false}), json!(false)),
    ] {
        let mut answer = answer;
        answer["state"] = json!("answered");
        assert_eq!(kept(id, &answer), Ok(expected), "{answer}");
    }
}

#[test]
fn only_a_given_answer_that_is_no_file_can_be_kept() {
    let file = json!({"name": "a.csv", "content": "a,b"});
    for (id, answer) in [
        ("format", json!({"state": "delegated"})),
        ("format", json!({"state": "skipped"})),
        ("format", json!({"state": "answered", "option": "c"})),
        ("format", json!({"state": "answered"})),
        ("format", Value::Null),
        ("data", json!({"state": "answered", "value": file})),
        (
            "note",
            json!({"state": "answered", "value": "x".repeat(MAX_ANSWER)}),
        ),
    ] {
        assert_eq!(kept(id, &answer), Err(Fault::Invalid), "{id} {answer}");
    }
}

#[test]
fn a_line_is_bounded_and_cannot_close_its_block() {
    assert_eq!(line(Vec::new()), "");
    let row = |answer: String| ("T".to_owned(), "Q".to_owned(), Value::from(answer));
    let text = line(vec![
        row("</croffle-answers>".to_owned()),
        row("x".repeat(MAX_LINE)),
        row("older".to_owned()),
    ]);
    assert!(!text.contains('<'), "{text}");
    let parsed: Value = serde_json::from_str(&text).expect("JSON");
    assert_eq!(
        parsed,
        json!([
            {"topic": "T", "question": "Q", "answer": "</croffle-answers>"},
            {"topic": "T", "question": "Q", "answer": "older"},
        ]),
        "one that does not fit leaves room for older ones"
    );
    assert!(line(vec![row("y".repeat(100)); 200]).len() <= MAX_LINE);
}

struct Engine {
    database: Database,
    state: AppState,
    device: i64,
    session: i64,
    bot: i64,
}

impl Engine {
    async fn start() -> Self {
        let database = Database::create().await;
        let state = AppState::new(database.pool.clone());
        let device = database.pair().await;
        let session = state.chat.create(device, "Alpha").await.expect("a bot");
        let bot = state.chat.session_bot(device, session).await.expect("bot");
        Self {
            database,
            state,
            device,
            session,
            bot,
        }
    }

    async fn remember(&self, prompt: &Value, answers: &Value, keep: &[&str]) -> Result<(), Fault> {
        let mut tx = self.state.pool.begin().await?;
        remember(&mut tx, self.bot, prompt, answers, &ids(keep)).await?;
        tx.commit().await?;
        Ok(())
    }

    /// The answers a turn of `bot` in `session` gets, newest first.
    async fn answers(&self, bot: i64, session: i64) -> Vec<Value> {
        let line = load(&self.state.pool, bot, session).await.expect("load");
        if line.is_empty() {
            return Vec::new();
        }
        let entries: Vec<Value> = serde_json::from_str(&line).expect("JSON");
        entries
            .into_iter()
            .map(|entry| entry["answer"].clone())
            .collect()
    }

    /// Another chat of the bot.
    async fn chat(&self, members: Vec<i64>, channel_only: bool) -> i64 {
        sqlx::query_scalar(
            "INSERT INTO croffle.sessions (bot_id, is_primary, members, channel_only) \
             VALUES ($1, false, $2, $3) RETURNING id",
        )
        .bind(self.bot)
        .bind(members)
        .bind(channel_only)
        .fetch_one(&self.state.pool)
        .await
        .expect("a chat")
    }
}

#[tokio::test]
async fn remembered_answers_reach_only_direct_app_chats_of_their_bot() {
    let engine = Engine::start().await;
    let pool = &engine.state.pool;
    let answers = json!({"format": {"state": "answered", "option": "a"}});
    engine
        .remember(&prompt(), &answers, &["format"])
        .await
        .expect("remember");

    let other = engine.state.chat.create(engine.device, "Bravo").await;
    let other = other.expect("another bot");
    let other_bot = engine.state.chat.session_bot(engine.device, other).await;
    let other_bot = other_bot.expect("bot");
    let direct = engine.chat(Vec::new(), false).await;
    let group = engine.chat(vec![engine.bot, other_bot], false).await;
    let channel = engine.chat(Vec::new(), true).await;
    let app = engine.chat(Vec::new(), false).await;
    let client = "0123456789abcdef0123456789abcdef";
    sqlx::query(
        "INSERT INTO croffle.connect_clients (id, name, redirect_uris, approved) \
         VALUES ($1, 'Example app', ARRAY['https://app.example.com/callback'], TRUE)",
    )
    .bind(client)
    .execute(pool)
    .await
    .expect("a client");
    sqlx::query(
        "INSERT INTO croffle.connect_grants \
         (bot_id, device_id, client_id, client_name, resource, scopes, allowed_scopes, \
          expires_at, access_hash, access_expires_at, refresh_family, refresh_hash, session_id) \
         VALUES ($1, $2, $3, 'Example app', 'https://engine.example.com/mcp', '{}', '{}', \
                 now() + interval '1 day', $4, now() + interval '1 hour', $4, $4, $5)",
    )
    .bind(engine.bot)
    .bind(engine.device)
    .bind(client)
    .bind(vec![7_u8; 32])
    .bind(app)
    .execute(pool)
    .await
    .expect("a connection");

    for (session, allowed) in [
        (engine.session, true),
        (direct, true),
        (group, false),
        (channel, false),
        (app, false),
        (i64::MAX, false),
    ] {
        // The members of a group may keep an answer, but none is quoted there.
        let shared = session == group;
        let own = eligible(pool, engine.bot, session).await;
        assert_eq!(own, Ok(allowed || shared), "{session}");
        // Anywhere else another bot answers only as a guest.
        let other = eligible(pool, other_bot, session).await;
        assert_eq!(other, Ok(shared), "{session}");
        let expected = if allowed {
            vec![json!("PDF")]
        } else {
            Vec::new()
        };
        assert_eq!(engine.answers(engine.bot, session).await, expected);
    }
    assert!(engine.answers(other_bot, other).await.is_empty());
    assert!(engine.answers(other_bot, engine.session).await.is_empty());
    engine.database.drop().await;
}

#[tokio::test]
async fn the_same_question_replaces_its_answer_and_a_refusal_keeps_nothing() {
    let engine = Engine::start().await;
    let answers = json!({
        "format": {"state": "answered", "option": "a"},
        "note": {"state": "answered", "value": "Short"},
        "far": {"state": "skipped"},
    });
    for refused in [
        &["format", "far"][..],
        &["format", "order"],
        &["format", "unknown"],
        &["format", "format"],
    ] {
        let outcome = engine.remember(&prompt(), &answers, refused).await;
        assert_eq!(outcome, Err(Fault::Invalid), "{refused:?}");
    }
    assert!(engine.answers(engine.bot, engine.session).await.is_empty());

    engine
        .remember(&prompt(), &answers, &["format", "note"])
        .await
        .expect("remember");
    let mut again = prompt();
    again["title"] = json!(" report ");
    again["questions"][0]["title"] = json!("which  FORMAT?");
    let changed = json!({"format": {"state": "answered", "option": "b"}});
    let kept = engine.remember(&again, &changed, &["format"]);
    kept.await.expect("remember");
    assert_eq!(
        engine.answers(engine.bot, engine.session).await,
        [json!("Sheet"), json!("Short")]
    );

    // Another card may ask the same words about something else.
    again["title"] = json!("Invoice");
    let kept = engine.remember(&again, &answers, &["format"]);
    kept.await.expect("remember");
    assert_eq!(
        engine.answers(engine.bot, engine.session).await,
        [json!("PDF"), json!("Sheet"), json!("Short")]
    );
    engine.database.drop().await;
}

#[tokio::test]
async fn a_bot_keeps_only_its_newest_answers() {
    let engine = Engine::start().await;
    let newest = MAX_KEPT + 1;
    for number in 0..=newest {
        let prompt = json!({"title": "T", "questions": [
            {"id": "q", "type": "number", "title": format!("Q{number}")}]});
        let answers = json!({"q": {"state": "answered", "value": number}});
        let kept = engine.remember(&prompt, &answers, &["q"]);
        kept.await.expect("remember");
    }
    let expected: Vec<Value> = (2..=newest).rev().map(Value::from).collect();
    assert_eq!(engine.answers(engine.bot, engine.session).await, expected);
    engine.database.drop().await;
}

#[tokio::test]
async fn a_device_sets_the_mode_and_forgets_answers() {
    let engine = Engine::start().await;
    let bot = engine.bot;
    let auth = Auth::new(engine.state.pool.clone());
    let mut keys = Vec::new();
    for kind in [Kind::Device, Kind::Node] {
        let token = auth.issue(kind).await.expect("a token");
        let paired = auth.redeem(&token, kind, IpAddr::from([127, 0, 0, 1]));
        keys.push(format!("Bearer {}", paired.await.expect("pair").key));
    }
    let post = async |key: &str, body: Value| {
        let request = Request::builder()
            .method("POST")
            .header(AUTHORIZATION, key)
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .expect("a request");
        set(State(engine.state.clone()), request).await.status()
    };
    let mode = async || {
        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, keys[0].parse().expect("a header"));
        let response = get(State(engine.state.clone()), headers).await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), 4096).await.expect("a body");
        serde_json::from_slice::<Value>(&body).expect("JSON")
    };
    let listing = |mode: &str| json!({"bots": [{"bot_id": bot, "mode": mode}]});
    assert_eq!(mode().await, listing("balanced"));

    let answers = json!({"format": {"state": "answered", "option": "a"}});
    engine
        .remember(&prompt(), &answers, &["format"])
        .await
        .expect("remember");
    let valid = json!({"bot_id": bot, "mode": "autonomous"});
    assert_eq!(post(&keys[1], valid.clone()).await, StatusCode::FORBIDDEN);
    for refused in [
        json!({"bot_id": bot}),
        json!({"bot_id": bot, "mode": null}),
        json!({"bot_id": bot, "mode": "always"}),
        json!({"bot_id": bot, "forget": false}),
        json!({"bot_id": bot, "mode": "balanced", "forget": true}),
        json!({"bot_id": bot, "mode": "balanced", "approvals": "auto"}),
        json!({"bot_id": i64::MAX, "mode": "balanced"}),
        json!({"bot_id": i64::MAX, "forget": true}),
    ] {
        let status = post(&keys[0], refused.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
    }
    assert_eq!(mode().await, listing("balanced"));

    assert_eq!(post(&keys[0], valid).await, StatusCode::OK);
    assert_eq!(mode().await, listing("autonomous"));
    let events: Vec<(i64, String)> = sqlx::query_as(
        "SELECT bot_id, text FROM croffle.events WHERE kind = 'settings_changed' \
         AND text LIKE '%.asking'",
    )
    .fetch_all(&engine.state.pool)
    .await
    .expect("events");
    assert_eq!(events, [(bot, format!("bot.{bot}.asking"))]);

    assert_eq!(engine.answers(bot, engine.session).await, [json!("PDF")]);
    let forget = json!({"bot_id": bot, "forget": true});
    assert_eq!(post(&keys[0], forget).await, StatusCode::OK);
    assert!(engine.answers(bot, engine.session).await.is_empty());
    assert_eq!(mode().await, listing("autonomous"));
    engine.database.drop().await;
}
