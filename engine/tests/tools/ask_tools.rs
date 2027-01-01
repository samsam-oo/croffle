//! `/ask` of AI turns, through the tool call and `GET`/`POST /api/asking`
//! as paired devices send it: the turn that asked, and it alone, gets the
//! first valid answer of any device; what is refused leaves the card open;
//! cancelled, expired, and interrupted cards take no more answers; any turn
//! can ask, for as long as it may run; and only the same private turn, in a group
//! that of the member that asked, can select answers to keep, never a
//! guest's. The same over the CLIs is in `ai/asking.rs`. Nested in
//! [`super`] for its [`Setup`].

use super::*;
use crate::support::{self, RawResponse};

#[path = "ask_tools/mentions.rs"]
mod mentions;
#[path = "ask_tools/photos.rs"]
mod photos;

const ASKING: &str = "/api/asking";
const MODES: &str = "/api/ai/asking";
/// Slack between the clocks of two database statements, in milliseconds.
const SLACK: i64 = 1000;

fn action(prompt: &Value) -> String {
    format!("/ask {prompt}")
}

fn remember(id: &str, questions: &[&str]) -> String {
    action(&json!({ "op": "remember", "request_id": id, "questions": questions }))
}

fn bearer(key: &str) -> String {
    format!("Authorization: Bearer {key}")
}

/// `POST`s `body` to `path` as it is, so that it may be malformed.
async fn send(setup: &Setup, path: &str, key: Option<&str>, body: &str) -> RawResponse {
    let mut headers = vec!["Content-Type: application/json".to_owned()];
    headers.extend(key.map(bearer));
    let headers: Vec<&str> = headers.iter().map(String::as_str).collect();
    support::request_with_body(setup.harness.addr(), "POST", path, &headers, body).await
}

async fn post(setup: &Setup, key: &str, body: &Value) -> RawResponse {
    send(setup, ASKING, Some(key), &body.to_string()).await
}

async fn read(setup: &Setup, path: &str) -> Value {
    let key = bearer(&setup.other.key);
    let response = support::request(setup.harness.addr(), "GET", path, &[&key]).await;
    assert_eq!(response.status, 200, "{response:?}");
    serde_json::from_str(&response.body).expect("JSON body")
}

/// The open cards as the other device is shown them.
async fn open(setup: &Setup) -> Vec<Value> {
    read(setup, ASKING).await["requests"]
        .as_array()
        .expect("requests")
        .clone()
}

/// `(status, answers)` of the stored card `id`.
async fn stored(setup: &Setup, id: &str) -> (String, Option<String>) {
    sqlx::query_as("SELECT status, answers FROM croffle.asking WHERE request_id = $1")
        .bind(id)
        .fetch_one(setup.pool())
        .await
        .expect("read card")
}

async fn cards(setup: &Setup) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM croffle.asking")
        .fetch_one(setup.pool())
        .await
        .expect("count cards")
}

async fn remembered(setup: &Setup) -> Vec<(i64, String, String)> {
    sqlx::query_as(
        "SELECT bot_id, question, answer::text FROM croffle.asking_preferences \
         ORDER BY bot_id, question",
    )
    .fetch_all(setup.pool())
    .await
    .expect("read remembered answers")
}

/// Every `ask_requested` text and `ask_resolved` record about card `id`,
/// in any session, in order, as (kind, session, bot, text).
async fn events(setup: &Setup, id: &str) -> Vec<(String, i64, i64, String)> {
    sqlx::query_as(
        "SELECT kind, session_id, bot_id, text FROM croffle.events \
         WHERE kind LIKE 'ask\\_%' AND strpos(text, $1) > 0 ORDER BY cursor",
    )
    .bind(id)
    .fetch_all(setup.pool())
    .await
    .expect("read card events")
}

/// The one record that card `id` was closed.
async fn resolved(setup: &Setup, id: &str) -> Value {
    let events = events(setup, id).await;
    let kinds: Vec<&str> = events.iter().map(|(kind, ..)| kind.as_str()).collect();
    assert_eq!(kinds, ["ask_requested", "ask_resolved"], "{events:?}");
    assert_eq!(events[0].3, id);
    serde_json::from_str(&events[1].3).expect("JSON record")
}

/// A card a call waits on.
struct Card {
    call: JoinHandle<Result<String, Fault>>,
    id: String,
}

impl Card {
    async fn new(setup: &Setup, prompt: &Value) -> Self {
        Self::of(setup, (setup.bot, setup.session, setup.turn), prompt).await
    }

    /// Asks `prompt` in the running turn `(bot, session, turn)`.
    async fn of(setup: &Setup, (bot, session, turn): (i64, i64, i64), prompt: &Value) -> Self {
        let call = setup.spawn_in(bot, session, turn, &action(prompt));
        let id = tokio::time::timeout(WAIT, async {
            loop {
                let id: Option<String> = sqlx::query_scalar(
                    "SELECT request_id FROM croffle.asking \
                     WHERE turn = $1 AND status = 'pending'",
                )
                .bind(turn)
                .fetch_optional(setup.pool())
                .await
                .expect("read cards");
                if let Some(id) = id {
                    return id;
                }
                assert!(!call.is_finished(), "the call ended without a card");
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("a card in time");
        Self { call, id }
    }

    fn answer(&self, answers: &Value) -> Value {
        json!({ "request_id": self.id, "status": "answered", "answers": answers })
    }

    fn cancel(&self) -> Value {
        json!({ "request_id": self.id, "status": "cancelled" })
    }

    /// What the turn gets.
    async fn result(self) -> Value {
        let text = finished(self.call).await.expect("the card was closed");
        serde_json::from_str(&text).expect("JSON result")
    }

    /// Answers as the other device, which must be taken.
    async fn settle(self, setup: &Setup, body: &Value) -> Value {
        post(setup, &setup.other.key, body)
            .await
            .assert_json(200, r#"{"ok":true}"#);
        self.result().await
    }
}

/// One required choice between `daily` and `weekly`.
fn pick() -> Value {
    json!({ "title": "Report", "questions": [choice()] })
}

fn choice() -> Value {
    json!({
        "id": "rhythm", "type": "single_select", "title": "How often?",
        "options": [
            { "id": "daily", "label": "Every day" },
            { "id": "weekly", "label": "Once a week" },
        ],
        "recommended": "weekly", "recommendation_reason": "Less to read.",
    })
}

fn picked(option: &str) -> Value {
    json!({ "rhythm": { "state": "answered", "option": option } })
}

/// A form with one question of most kinds.
fn form() -> Value {
    json!({
        "title": "Plan the launch",
        "presentation": "form",
        "questions": [
            choice(),
            { "id": "places", "type": "multi_select", "title": "Where?",
              "options": [{ "id": "web", "label": "Website" }, { "id": "mail", "label": "Mail" },
                          { "id": "shop", "label": "Shop" }],
              "validation": { "min_selected": 1, "max_selected": 2 } },
            { "id": "paid", "type": "boolean", "title": "Paid ads?" },
            { "id": "budget", "type": "number", "title": "Budget?", "unit": "EUR",
              "validation": { "min": 10, "max": 500 },
              "visible_when": { "question": "paid", "equals": true } },
            { "id": "why", "type": "textarea", "title": "Why not?",
              "visible_when": { "question": "paid", "equals": false } },
            { "id": "venue", "type": "single_select", "title": "Venue?", "allow_other": true,
              "options": [{ "id": "hall", "label": "Hall" }, { "id": "park", "label": "Park" }] },
            { "id": "color", "type": "color", "title": "Color?", "allow_delegate": true },
            { "id": "notes", "type": "text", "title": "Anything else?", "required": false },
            { "id": "days", "type": "date_range", "title": "When?" },
            { "id": "order", "type": "ranking", "title": "What first?",
              "options": [{ "id": "a", "label": "Speed" }, { "id": "b", "label": "Cost" }] },
            { "id": "list", "type": "file", "title": "Guest list?" },
        ],
    })
}

/// A valid answer to every visible question of [`form`].
fn filled() -> Value {
    json!({
        "rhythm": { "state": "answered", "option": "weekly" },
        "places": { "state": "answered", "options": ["web", "mail"] },
        "paid": { "state": "answered", "value": true },
        "budget": { "state": "answered", "value": 120 },
        "venue": { "state": "answered", "other": "The old mill" },
        "color": { "state": "delegated" },
        "notes": { "state": "skipped" },
        "days": { "state": "answered", "value": { "start": "2030-05-01", "end": "2030-05-03" } },
        "order": { "state": "answered", "options": ["b", "a"] },
        "list": { "state": "answered",
                  "value": { "name": "guests.csv", "content": "name\nguest-sentinel\n" } },
    })
}

#[tokio::test]
async fn multiline_text_and_free_answers_reach_the_turn_unchanged() {
    let setup = Setup::start().await;
    let prompt = json!({
        "title": "Notes",
        "questions": [
            { "id": "short", "type": "text", "title": "Short" },
            { "id": "long", "type": "textarea", "title": "Long", "default": "one\ntwo" },
            { "id": "choice", "type": "single_select", "title": "Choice", "allow_other": true,
              "options": [{ "id": "a", "label": "A" }, { "id": "b", "label": "B" }] }
        ]
    });
    let card = Card::new(&setup, &prompt).await;
    let id = card.id.clone();
    assert_eq!(
        open(&setup).await[0]["prompt"]["questions"][1]["default"],
        "one\ntwo"
    );
    let answers = json!({
        "short": { "state": "answered", "value": "  first\n다음 👍\n" },
        "long": { "state": "answered", "value": "one\r\n\r\nOther question: yes\u{2028}last" },
        "choice": { "state": "answered", "other": "my\nown\r\nanswer" }
    });
    for (question, invalid) in [
        (
            "short",
            json!({ "state": "answered", "value": format!("{}\n👍", "가".repeat(499)) }),
        ),
        (
            "long",
            json!({ "state": "answered", "value": format!("{}\n👍", "가".repeat(3999)) }),
        ),
        (
            "choice",
            json!({ "state": "answered", "other": format!("{}\n👍", "가".repeat(499)) }),
        ),
        (
            "short",
            json!({ "state": "answered", "value": "first\n\u{202e}last" }),
        ),
        (
            "choice",
            json!({ "state": "answered", "other": format!("first\n{}", fake_credential()) }),
        ),
    ] {
        let invalid = with(answers.clone(), question, invalid);
        let response = post(&setup, &setup.other.key, &card.answer(&invalid)).await;
        assert_eq!(response.status, 400, "{question}: {response:?}");
        assert!(
            !card.call.is_finished(),
            "a refused answer leaves the card open"
        );
    }
    let body = card.answer(&answers);
    let result = card.settle(&setup, &body).await;
    assert_eq!(
        result, body,
        "the calling AI receives all original line breaks"
    );
    let (_, kept) = stored(&setup, &id).await;
    let kept: Value = serde_json::from_str(kept.as_deref().expect("answers")).expect("JSON");
    assert_eq!(kept, answers);
    let record = resolved(&setup, &id).await;
    assert_eq!(
        record["summary"],
        "Short: first 다음 👍\nLong: one Other question: yes last\nChoice: my own answer"
    );
}

#[tokio::test]
async fn a_mixed_answer_reaches_the_turn_and_only_a_summary_is_kept() {
    let setup = Setup::start().await;
    let card = Card::new(&setup, &form()).await;
    let id = card.id.clone();
    assert!(
        id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
        "{id}"
    );

    // Any paired device finds it, also one that connects only now.
    let shown = open(&setup).await;
    assert_eq!(shown.len(), 1, "{shown:?}");
    let shown = &shown[0];
    assert_eq!(shown["request_id"], json!(id));
    assert_eq!(shown["session_id"], json!(setup.session.to_string()));
    assert_eq!(shown["bot_id"], json!(setup.bot.to_string()));
    assert_eq!(shown["turn"], json!(setup.turn.to_string()));
    assert!(shown.get("can_remember").is_none());
    assert_eq!(shown.get("expires_at_ms"), Some(&Value::Null));
    assert!(shown["prompt"].get("timeout_seconds").is_none());
    assert_eq!(shown["prompt"]["title"], "Plan the launch");
    let asked: Vec<&Value> = shown["prompt"]["questions"]
        .as_array()
        .expect("questions")
        .iter()
        .map(|question| &question["id"])
        .collect();
    assert_eq!(
        asked,
        [
            "rhythm", "places", "paid", "budget", "why", "venue", "color", "notes", "days",
            "order", "list"
        ]
    );
    assert!(!card.call.is_finished());

    let answers = filled();
    let body = card.answer(&answers);
    let result = card.settle(&setup, &body).await;
    assert_eq!(result, body, "exactly what the user answered");

    assert!(open(&setup).await.is_empty());
    let record = resolved(&setup, &id).await;
    assert_eq!(record["request_id"], json!(id));
    assert_eq!(record["status"], "answered");
    assert_eq!(record["title"], "Plan the launch");
    assert!(
        record.get("image_count").is_none(),
        "text-only cards keep their old record"
    );
    let summary = record["summary"].as_str().expect("summary");
    assert!(summary.len() <= 1024, "{}", summary.len());
    assert!(summary.contains("Once a week"), "labels: {summary}");
    let kept: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.events e WHERE strpos(e::text, 'guest-sentinel') > 0",
    )
    .fetch_one(setup.pool())
    .await
    .expect("search the log");
    assert_eq!(kept, 0, "no file content in the log");
    // It is no approval, though risky actions wait for one here.
    let approvals: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.approvals")
        .fetch_one(setup.pool())
        .await
        .expect("count approvals");
    assert_eq!(approvals, 0);
    assert!(remembered(&setup).await.is_empty());

    // The answers go with the turn; the card stays answered.
    setup.expire(setup.turn).await;
    assert_eq!(stored(&setup, &id).await, ("answered".to_owned(), None));
    let gone = setup.execute(&remember(&id, &["rhythm"])).await;
    assert_eq!(gone, Err(Fault::Invalid));
    assert_eq!(resolved(&setup, &id).await, record);
    setup.harness.finish().await;
}

#[tokio::test]
async fn the_first_of_two_devices_answers() {
    let setup = Setup::start().await;
    let card = Card::new(&setup, &pick()).await;
    let id = card.id.clone();
    let (daily, weekly) = (
        card.answer(&picked("daily")),
        card.answer(&picked("weekly")),
    );
    let (first, second) = tokio::join!(
        post(&setup, &setup.device.key, &daily),
        post(&setup, &setup.other.key, &weekly)
    );
    let mut statuses = [first.status, second.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409], "{first:?} {second:?}");
    let won = if first.status == 200 { &daily } else { &weekly };
    assert_eq!(card.result().await, *won);

    // Too late for another answer or a cancellation.
    let cancel = json!({ "request_id": id, "status": "cancelled" });
    for body in [&daily, &weekly, &cancel] {
        let response = post(&setup, &setup.other.key, body).await;
        assert_eq!(response.status, 409, "{response:?}");
    }
    assert_eq!(resolved(&setup, &id).await["status"], "answered");
    assert!(remembered(&setup).await.is_empty());
    setup.harness.finish().await;
}

/// `answers` with `id` changed, or left out for null.
fn with(mut answers: Value, id: &str, answer: Value) -> Value {
    let map = answers.as_object_mut().expect("answers");
    if answer.is_null() {
        map.remove(id);
    } else {
        map.insert(id.to_owned(), answer);
    }
    answers
}

#[tokio::test]
async fn a_refused_answer_leaves_the_card_open() {
    let setup = Setup::start().await;
    let card = Card::new(&setup, &form()).await;
    let id = card.id.clone();
    let answered = |value: Value| json!({ "state": "answered", "value": value });
    let chosen = |options: Value| json!({ "state": "answered", "options": options });
    for (question, answer) in [
        // Left out though required, and given though hidden or unknown.
        ("rhythm", Value::Null),
        ("why", answered(json!("hidden"))),
        ("stranger", answered(json!("x"))),
        // No such choice, two answers in one, and nothing at all.
        ("rhythm", json!({ "state": "answered", "option": "yearly" })),
        (
            "rhythm",
            json!({ "state": "answered", "option": "daily", "other": "x" }),
        ),
        ("rhythm", json!({ "state": "answered" })),
        ("rhythm", json!({ "state": "pending", "option": "daily" })),
        // What this question does not offer.
        ("rhythm", json!({ "state": "answered", "other": "Hourly" })),
        ("rhythm", json!({ "state": "delegated" })),
        ("rhythm", json!({ "state": "skipped" })),
        ("places", chosen(json!([]))),
        ("places", chosen(json!(["web", "mail", "shop"]))),
        ("places", chosen(json!(["web", "web"]))),
        ("paid", answered(json!("yes"))),
        ("budget", answered(json!(501))),
        ("budget", answered(json!("120"))),
        ("budget", Value::Null),
        (
            "days",
            answered(json!({ "start": "2030-05-03", "end": "2030-05-01" })),
        ),
        (
            "days",
            answered(json!({ "start": "2030-02-30", "end": "2030-05-01" })),
        ),
        ("order", chosen(json!(["a"]))),
        (
            "list",
            answered(json!({ "name": "big.txt", "content": "x".repeat(16 * 1024 + 1) })),
        ),
        // The answer goes on to a model: no credentials.
        (
            "venue",
            json!({ "state": "answered", "other": fake_credential() }),
        ),
    ] {
        let answers = with(filled(), question, answer);
        let response = post(&setup, &setup.other.key, &card.answer(&answers)).await;
        assert_eq!(response.status, 400, "{question}: {answers}: {response:?}");
    }

    let whole = card.answer(&filled());
    let mut bodies = vec![
        json!({ "request_id": id, "status": "answered" }),
        json!({ "request_id": id, "status": "expired" }),
        json!({ "request_id": id }),
        json!({ "request_id": "0".repeat(32), "status": "cancelled" }),
        json!({ "request_id": "nope", "status": "cancelled" }),
        json!([]),
    ];
    for (field, value) in [
        ("session_id", json!(setup.session)),
        // Even a valid answer cannot opt into storage on the device.
        ("remember", json!(["rhythm"])),
        ("remember", json!([])),
    ] {
        let mut body = whole.clone();
        body[field] = value;
        bodies.push(body);
    }
    let mut cancelled = card.cancel();
    cancelled["remember"] = json!(["rhythm"]);
    bodies.push(cancelled);
    for body in &bodies {
        let response = post(&setup, &setup.other.key, body).await;
        assert_eq!(response.status, 400, "{body}: {response:?}");
    }
    // The same question answered twice in one body.
    let twice = format!(
        r#"{{"request_id":"{id}","status":"answered","answers":{{"rhythm":{one},"rhythm":{one}}}}}"#,
        one = json!({ "state": "answered", "option": "daily" })
    );
    let response = send(&setup, ASKING, Some(&setup.other.key), &twice).await;
    assert_eq!(response.status, 400, "{response:?}");

    assert!(!card.call.is_finished());
    assert_eq!(stored(&setup, &id).await, ("pending".to_owned(), None));
    assert_eq!(events(&setup, &id).await.len(), 1, "only asked so far");
    assert!(remembered(&setup).await.is_empty());
    assert_eq!(card.settle(&setup, &whole).await, whole);
    setup.harness.finish().await;
}

#[tokio::test]
async fn only_an_active_paired_device_sees_and_answers_a_card() {
    let setup = Setup::start().await;
    let card = Card::new(&setup, &pick()).await;
    let revoked = pair(setup.pool(), Kind::Device, 4).await;
    Auth::new(setup.pool().clone())
        .revoke(revoked.id)
        .await
        .expect("revoke a device");
    let answer = card.answer(&picked("daily"));
    for (key, status) in [
        (None, 401),
        (Some(setup.node.key.as_str()), 403),
        (Some(revoked.key.as_str()), 401),
    ] {
        let headers: Vec<String> = key.map(bearer).into_iter().collect();
        let headers: Vec<&str> = headers.iter().map(String::as_str).collect();
        let seen = support::request(setup.harness.addr(), "GET", ASKING, &headers).await;
        assert_eq!(seen.status, status, "{seen:?}");
        assert!(!seen.body.contains(&card.id), "{seen:?}");
        let refused = send(&setup, ASKING, key, &answer.to_string()).await;
        assert_eq!(refused.status, status, "{refused:?}");
    }
    assert_eq!(card.settle(&setup, &answer).await, answer);
    setup.harness.finish().await;
}

#[tokio::test]
async fn cancelled_and_expired_cards_are_no_answers() {
    let setup = Setup::start().await;
    let card = Card::new(&setup, &pick()).await;
    let id = card.id.clone();
    let cancel = card.cancel();
    assert_eq!(card.settle(&setup, &cancel).await, cancel);
    let record = resolved(&setup, &id).await;
    let closed = |id: &str, status: &str| json!({ "request_id": id, "status": status, "title": "Report", "summary": "" });
    assert_eq!(record, closed(&id, "cancelled"));
    let cancelled = setup.execute(&remember(&id, &["rhythm"])).await;
    assert_eq!(cancelled, Err(Fault::Invalid));

    // The same turn may ask again; the recommendation never stands in for
    // an answer that does not come.
    let mut brief = pick();
    brief["timeout_seconds"] = json!(1);
    let card = Card::new(&setup, &brief).await;
    let id = card.id.clone();
    let late = card.answer(&picked("weekly"));
    let result = card.result().await;
    assert_eq!(result, json!({ "request_id": id, "status": "expired" }));
    let response = post(&setup, &setup.other.key, &late).await;
    assert_eq!(response.status, 409, "{response:?}");
    assert_eq!(resolved(&setup, &id).await, closed(&id, "expired"));
    let expired = setup.execute(&remember(&id, &["rhythm"])).await;
    assert_eq!(expired, Err(Fault::Invalid));
    assert!(remembered(&setup).await.is_empty());
    assert!(open(&setup).await.is_empty());

    let asked = cards(&setup).await;
    for seconds in [json!(0), json!(-1), json!(3601), json!(1.5), json!("60")] {
        brief["timeout_seconds"] = seconds;
        assert_eq!(
            setup.execute(&action(&brief)).await,
            Err(Fault::Invalid),
            "{brief}"
        );
    }
    assert_eq!(cards(&setup).await, asked);
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_waiting_card_holds_up_no_other_call_but_a_second_card() {
    let setup = Setup::start().await;
    let card = Card::new(&setup, &pick()).await;
    let pending = setup.execute(&remember(&card.id, &["rhythm"])).await;
    assert_eq!(pending, Err(Fault::Invalid));
    let second = setup.execute(&action(&form())).await.expect("told so");
    assert!(second.starts_with("error: conflict"), "{second}");
    let task = setup.execute(r#"/task {"op":"list"}"#).await;
    assert!(task.is_ok(), "{task:?}");
    assert!(!card.call.is_finished());
    assert_eq!(cards(&setup).await, 1);
    let answer = card.answer(&picked("daily"));
    assert_eq!(card.settle(&setup, &answer).await, answer);
    setup.harness.finish().await;
}

#[tokio::test]
async fn stop_cancels_a_card_and_recovery_preserves_the_next_one() {
    let setup = Setup::start().await;
    let device = &setup.other.key;

    // Stopped: too late to answer, even before the turn has ended.
    let stopped = Card::new(&setup, &pick()).await;
    let id = stopped.id.clone();
    let answer = stopped.answer(&picked("daily"));
    let stop = setup
        .chat
        .cancel(setup.device.id, setup.session, setup.turn);
    assert_eq!(stop.await, Ok(()));
    let late = post(&setup, device, &answer).await;
    assert_eq!(late.status, 409, "{late:?}");
    assert!(open(&setup).await.is_empty());
    assert_eq!(finished(stopped.call).await, Err(Fault::Conflict));
    setup.expire(setup.turn).await;
    assert_eq!(resolved(&setup, &id).await["status"], "interrupted");

    // The next turn neither inherits it nor is answered by it.
    let turn = appended(&setup, setup.session, "ai_started", "").await;
    setup.update(turn, false, HOUR).await;
    let next = Card::of(&setup, (setup.bot, setup.session, turn), &pick()).await;
    assert_ne!(next.id, id);
    let late = post(&setup, device, &answer).await;
    assert_eq!(late.status, 409, "{late:?}");
    assert!(!next.call.is_finished());

    // The engine stopped while it waited. A late answer survives even
    // another restart, and two devices cannot both submit it.
    let id = next.id.clone();
    let answer = next.answer(&picked("daily"));
    next.call.abort();
    assert!(next.call.await.is_err_and(|end| end.is_cancelled()));
    for _ in 0..2 {
        croffle_engine::chat::recover(setup.pool())
            .await
            .expect("recover");
    }
    assert_eq!(open(&setup).await[0]["request_id"], id);
    let (a, b) = tokio::join!(
        post(&setup, device, &answer),
        post(&setup, &setup.device.key, &answer)
    );
    let mut statuses = [a.status, b.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409]);
    croffle_engine::chat::recover(setup.pool())
        .await
        .expect("recover");
    assert_eq!(resolved(&setup, &id).await["status"], "answered");
    assert!(stored(&setup, &id).await.1.is_some());
    assert!(open(&setup).await.is_empty());
    setup.harness.finish().await;
}

/// Appends a `kind` event of the setup's bot to `session`; answers its
/// cursor.
async fn appended(setup: &Setup, session: i64, kind: &str, text: &str) -> i64 {
    let event = v1::Event {
        kind: kind.to_owned(),
        bot_id: setup.bot,
        session_id: session,
        text: text.to_owned(),
        ..v1::Event::default()
    };
    setup
        .events
        .append(setup.device.id, event)
        .await
        .expect("append event")
        .cursor
}

/// Two bots answering together in a group and one of them in its own chat
/// each ask: every answer goes to the turn that asked, no bot asks in
/// another's turn, and the end of one turn leaves the other cards open.
#[tokio::test]
async fn cards_of_a_group_and_a_direct_chat_stay_apart() {
    let setup = Setup::start().await;
    let device = &setup.other.key;
    let (member, direct, direct_turn) = setup.chat_of("member").await;
    let lead = setup.bot;
    let group: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, members, is_primary, title) \
         VALUES ($1, ARRAY[$1, $2], false, 'Room') RETURNING id",
    )
    .bind(lead)
    .bind(member)
    .fetch_one(setup.pool())
    .await
    .expect("add group");
    let mut turns = Vec::new();
    for bot in [lead, member] {
        let started = v1::Event {
            kind: "ai_started".to_owned(),
            bot_id: bot,
            session_id: group,
            ..v1::Event::default()
        };
        let started = setup.events.append(setup.device.id, started).await;
        turns.push(started.expect("start turn").cursor);
    }
    sqlx::query(
        "UPDATE croffle.sessions SET ai_turn = $2, parallel_turns = ARRAY[$3::bigint], \
         lease = nextval('croffle.session_leases'), \
         lease_expires = now() + interval '1 hour' WHERE id = $1",
    )
    .bind(group)
    .bind(turns[0])
    .bind(turns[1])
    .execute(setup.pool())
    .await
    .expect("lease group");

    for (bot, turn) in [(lead, turns[1]), (member, turns[0]), (lead, direct_turn)] {
        let session = if turn == direct_turn { direct } else { group };
        let call = setup.spawn_in(bot, session, turn, &action(&pick()));
        let refused = match finished(call).await {
            Ok(told) => told.starts_with("error: "),
            Err(_) => true,
        };
        assert!(refused, "bot {bot} in turn {turn}");
    }
    assert_eq!(cards(&setup).await, 0);

    let by_lead = Card::of(&setup, (lead, group, turns[0]), &pick()).await;
    let by_member = Card::of(&setup, (member, group, turns[1]), &pick()).await;
    let alone = Card::of(&setup, (member, direct, direct_turn), &pick()).await;
    let mut shown: Vec<(Value, Value, Value)> = open(&setup)
        .await
        .into_iter()
        .map(|card| {
            (
                card["session_id"].clone(),
                card["bot_id"].clone(),
                card["request_id"].clone(),
            )
        })
        .collect();
    let card = |session: i64, bot: i64, card: &Card| {
        (
            json!(session.to_string()),
            json!(bot.to_string()),
            json!(card.id),
        )
    };
    let mut expected = vec![
        card(group, lead, &by_lead),
        card(group, member, &by_member),
        card(direct, member, &alone),
    ];
    shown.sort_by_key(|card| card.2.to_string());
    expected.sort_by_key(|card| card.2.to_string());
    assert_eq!(shown, expected);

    // The lead's turn ends first, unanswered.
    let id = by_lead.id.clone();
    let late = by_lead.answer(&picked("weekly"));
    by_lead.call.abort();
    assert!(by_lead.call.await.is_err_and(|end| end.is_cancelled()));
    let mut tx = setup.pool().begin().await.expect("begin");
    sqlx::query("UPDATE croffle.sessions SET ai_turn = $2, parallel_turns = '{}' WHERE id = $1")
        .bind(group)
        .bind(turns[1])
        .execute(&mut *tx)
        .await
        .expect("end the lead's turn");
    tools::expire(&mut tx, group, turns[0])
        .await
        .expect("expire");
    tx.commit().await.expect("commit");
    assert_eq!(stored(&setup, &id).await.0, "pending");
    let late = post(&setup, device, &late).await;
    assert_eq!(late.status, 200, "{late:?}");
    for waiting in [&by_member, &alone] {
        assert_eq!(stored(&setup, &waiting.id).await.0, "pending");
        assert!(!waiting.call.is_finished());
    }

    let id = by_member.id.clone();
    let answer = by_member.answer(&picked("daily"));
    assert_eq!(by_member.settle(&setup, &answer).await, answer);
    // This same bot cannot save it in its own chat, only where it asked.
    let save = remember(&id, &["rhythm"]);
    let elsewhere = setup.spawn_in(member, direct, direct_turn, &save);
    assert_eq!(finished(elsewhere).await, Err(Fault::Invalid));
    assert!(remembered(&setup).await.is_empty());
    let here = setup.spawn_in(member, group, turns[1], &save);
    assert_eq!(finished(here).await, Ok(r#"{"ok":true}"#.to_owned()));
    let kept = [(member, "How often?".to_owned(), r#""Every day""#.to_owned())];
    assert_eq!(remembered(&setup).await, kept);
    assert!(!alone.call.is_finished());
    assert!(
        events(&setup, &id)
            .await
            .iter()
            .all(|(_, session, bot, _)| (*session, *bot) == (group, member))
    );
    let answer = alone.answer(&picked("weekly"));
    assert_eq!(alone.settle(&setup, &answer).await, answer);

    // A guest of the group gets its card and keeps the answer for itself.
    let (guest, ..) = setup.chat_of("guest").await;
    let turn = setup.start_turn(guest, group).await;
    let card = Card::of(&setup, (guest, group, turn), &pick()).await;
    let save = remember(&card.id, &["rhythm"]);
    let answer = card.answer(&picked("weekly"));
    assert_eq!(card.settle(&setup, &answer).await, answer);
    let saved = finished(setup.spawn_in(guest, group, turn, &save)).await;
    assert_eq!(saved, Ok(r#"{"ok":true}"#.to_owned()));
    let kept = [
        kept,
        [(
            guest,
            "How often?".to_owned(),
            r#""Once a week""#.to_owned(),
        )],
    ]
    .concat();
    assert_eq!(remembered(&setup).await, kept);
    setup.harness.finish().await;
}

/// The browser is the bot's own, so its card can offer it in every chat, a
/// guest's too.
#[tokio::test]
async fn control_is_handed_over_in_every_chat() {
    let setup = Setup::start().await;
    let (member, ..) = setup.chat_of("member").await;
    let group: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, members, is_primary, title) \
         VALUES ($1, ARRAY[$1, $2], false, 'Room') RETURNING id",
    )
    .bind(member)
    .bind(setup.bot)
    .fetch_one(setup.pool())
    .await
    .expect("add group");
    let hidden: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, title, channel_only) \
         VALUES ($1, false, 'Channel', true) RETURNING id",
    )
    .bind(member)
    .fetch_one(setup.pool())
    .await
    .expect("add a channel's chat");
    let (guest, ..) = setup.chat_of("guest").await;
    let mut step = pick();
    step["questions"][0]["take_control"] = json!(true);
    for (bot, session) in [(guest, group), (member, group), (member, hidden)] {
        let turn = setup.start_turn(bot, session).await;
        let card = Card::of(&setup, (bot, session, turn), &step).await;
        let shown = open(&setup).await;
        assert_eq!(
            shown[0]["prompt"]["questions"][0]["take_control"],
            json!(true)
        );
        let answer = card.answer(&picked("daily"));
        assert_eq!(card.settle(&setup, &answer).await, answer);
    }
    setup.harness.finish().await;
}

/// Whatever started it, a turn gets its card and the answer. One in a chat
/// that only a channel uses shows it without naming that chat.
#[tokio::test]
async fn any_turn_can_ask() {
    let setup = Setup::start().await;
    for cause in [
        "user",
        "scheduled",
        "check_back",
        "assignment",
        "bot_message",
        "report",
        "notice",
        "job_done",
    ] {
        let cursor = appended(&setup, setup.session, cause, "Look at the build.").await;
        let turn = appended(&setup, setup.session, "ai_started", &cursor.to_string()).await;
        setup.update(turn, false, HOUR).await;
        let card = Card::of(&setup, (setup.bot, setup.session, turn), &pick()).await;
        let answer = card.answer(&picked("daily"));
        assert_eq!(card.settle(&setup, &answer).await, answer, "{cause}");
    }
    sqlx::query("UPDATE croffle.sessions SET connected_app = true WHERE id = $1")
        .bind(setup.session)
        .execute(setup.pool())
        .await
        .expect("make it a connected app's chat");
    let turn = appended(&setup, setup.session, "ai_started", "").await;
    setup.update(turn, false, HOUR).await;
    let card = Card::of(&setup, (setup.bot, setup.session, turn), &pick()).await;
    let cancel = card.cancel();
    assert_eq!(card.settle(&setup, &cancel).await, cancel);

    let hidden: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, title, channel_only) \
         VALUES ($1, false, 'secret-room', true) RETURNING id",
    )
    .bind(setup.bot)
    .fetch_one(setup.pool())
    .await
    .expect("add a channel's chat");
    let turn = setup.start_turn(setup.bot, hidden).await;
    let before = setup.events.latest().await.expect("latest cursor");
    let card = Card::of(&setup, (setup.bot, hidden, turn), &pick()).await;
    let id = card.id.clone();
    let shown = open(&setup).await;
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert_eq!(shown[0]["request_id"], json!(id));
    assert_eq!(shown[0]["session_id"], "0");
    assert_eq!(shown[0]["bot_id"], json!(setup.bot.to_string()));
    assert!(!shown[0].to_string().contains("secret-room"), "{shown:?}");
    let answer = card.answer(&picked("weekly"));
    assert_eq!(card.settle(&setup, &answer).await, answer);
    assert!(open(&setup).await.is_empty());
    assert_eq!(resolved(&setup, &id).await["status"], "answered");
    // The log itself keeps the chat, for the engine alone.
    let log = setup.events.page(before).await.expect("read the log");
    assert!(
        log.iter().all(|event| event.session_id == hidden),
        "{log:?}"
    );

    // The owner still sees only channel approvals after the turn ends.
    let card = Card::of(&setup, (setup.bot, hidden, turn), &pick()).await;
    let (id, late) = (card.id.clone(), card.answer(&picked("daily")));
    card.call.abort();
    let mut tx = setup.pool().begin().await.expect("begin");
    tools::expire(&mut tx, hidden, turn).await.expect("expire");
    tx.commit().await.expect("commit");
    croffle_engine::chat::recover(setup.pool())
        .await
        .expect("recover");
    let pending = open(&setup).await;
    assert_eq!(pending[0]["session_id"], "0");
    let late = post(&setup, &setup.other.key, &late).await;
    assert_eq!(late.status, 200, "{late:?}");
    assert_eq!(resolved(&setup, &id).await["status"], "answered");
    Auth::new(setup.pool().clone())
        .revoke(setup.other.id)
        .await
        .expect("revoke the submitting device before delivery");
    assert_eq!(stored(&setup, &id).await.1, None);
    setup.harness.finish().await;
}

/// Leave a real untimed card open after its calling turn has gone away.
async fn detached_card(setup: &Setup, session: i64, prompt: &Value) -> String {
    let turn = setup.start_turn(setup.bot, session).await;
    let card = Card::of(setup, (setup.bot, session, turn), prompt).await;
    card.call.abort();
    let _ = card.call.await;
    card.id
}

async fn hidden_chat(setup: &Setup) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, channel_only) \
         VALUES ($1, false, true) RETURNING id",
    )
    .bind(setup.bot)
    .fetch_one(setup.pool())
    .await
    .expect("hidden chat")
}

#[tokio::test]
async fn open_cards_have_a_serialized_session_limit_and_reserve_owner_capacity() {
    let setup = Setup::start().await;
    let hidden = hidden_chat(&setup).await;
    for _ in 0..47 {
        detached_card(&setup, hidden, &pick()).await;
    }
    let first = setup.start_turn(setup.bot, hidden).await;
    let second = setup.start_turn(setup.bot, hidden).await;
    sqlx::query("UPDATE croffle.sessions SET parallel_turns = ARRAY[$2::bigint] WHERE id = $1")
        .bind(hidden)
        .bind(first)
        .execute(setup.pool())
        .await
        .expect("parallel turns");
    let a = setup.spawn_in(setup.bot, hidden, first, &action(&pick()));
    let b = setup.spawn_in(setup.bot, hidden, second, &action(&pick()));
    tokio::time::timeout(WAIT, async {
        while !a.is_finished() && !b.is_finished() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("one admission is refused");
    let (refused, waiting) = if a.is_finished() { (a, b) } else { (b, a) };
    assert_eq!(finished(refused).await, Err(Fault::Limited));
    waiting.abort();
    let _ = waiting.await;
    assert_eq!(open(&setup).await.len(), 48);
    let owner = Card::new(&setup, &pick()).await;
    let answer = owner.answer(&picked("daily"));
    owner.settle(&setup, &answer).await;
    setup.harness.finish().await;
}

#[tokio::test]
async fn open_cards_have_an_account_limit_across_hidden_sessions() {
    let setup = Setup::start().await;
    let mut last = 0;
    for count in [48, 48, 32] {
        last = hidden_chat(&setup).await;
        for _ in 0..count {
            detached_card(&setup, last, &pick()).await;
        }
    }
    let turn = setup.start_turn(setup.bot, last).await;
    assert_eq!(
        finished(setup.spawn_in(setup.bot, last, turn, &action(&pick()))).await,
        Err(Fault::Limited),
    );
    let owner = Card::new(&setup, &pick()).await;
    let answer = owner.answer(&picked("weekly"));
    owner.settle(&setup, &answer).await;
    assert!(read(&setup, ASKING).await.to_string().len() < 5 * 1024 * 1024);
    setup.harness.finish().await;
}

#[tokio::test]
async fn open_prompt_bytes_leave_the_question_list_below_the_client_limit() {
    let setup = Setup::start().await;
    let hidden = hidden_chat(&setup).await;
    let options: Vec<Value> = (0..30)
        .map(|n| {
            json!({
                "id": format!("option{n}"), "label": format!("Option {n}"),
                "description": "x".repeat(450),
            })
        })
        .collect();
    let questions: Vec<Value> = (0..4)
        .map(|n| {
            json!({
                "id":format!("question{n}"), "type":"single_select", "title":"Choose",
                "options": options,
            })
        })
        .collect();
    let prompt = json!({"title":"Details", "questions":questions});
    for _ in 0..34 {
        detached_card(&setup, hidden, &prompt).await;
    }
    let turn = setup.start_turn(setup.bot, hidden).await;
    assert_eq!(
        finished(setup.spawn_in(setup.bot, hidden, turn, &action(&prompt))).await,
        Err(Fault::Limited),
    );
    let shown = read(&setup, ASKING).await;
    assert_eq!(shown["requests"].as_array().expect("cards").len(), 34);
    assert!(shown.to_string().len() < 3 * 1024 * 1024);
    setup.harness.finish().await;
}

#[tokio::test]
async fn an_inline_card_keeps_checkpointing_an_earlier_undelivered_answer() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let first = Card::new(&setup, &pick()).await;
    let request = first.id.clone();
    let answer = first.answer(&picked("daily"));
    sqlx::query("UPDATE croffle.asking SET created_at = now() - interval '2 minutes'")
        .execute(setup.pool())
        .await
        .expect("release the first call");
    assert_eq!(first.result().await["status"], "pending");
    post(&setup, &setup.other.key, &answer)
        .await
        .assert_json(200, r#"{"ok":true}"#);
    let second = Card::new(&setup, &pick()).await;
    let answer = second.answer(&picked("weekly"));
    second.settle(&setup, &answer).await;
    let action = r#"/task {"op":"create","title":"Deliver the report"}"#;
    setup.execute(action).await.expect("one task");
    let prior: Vec<u8> =
        sqlx::query_scalar("SELECT prior_calls FROM croffle.asking WHERE request_id = $1")
            .bind(request)
            .fetch_one(setup.pool())
            .await
            .expect("checkpoint");
    let mut resumed = Focus::default();
    resumed.resume_after(&prior);
    let repeated = tools::execute(&setup.context(), &resumed, action).await;
    assert_eq!(repeated.map(|output| output.text), Err(Fault::Conflict));
    setup.harness.finish().await;
}

#[tokio::test]
async fn only_explicit_deadlines_are_capped_by_the_turn() {
    let setup = Setup::start().await;
    let mut brief = pick();
    brief["timeout_seconds"] = json!(60);
    for (age, prompt, left) in [
        (0, pick(), 0),
        (50 * 60, pick(), 0),
        (50 * 60, brief.clone(), 60),
        (3590, brief, 10),
    ] {
        let turn: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.events \
                 (actor_id, kind, bot_id, session_id, approval_id, text, created_at_ms) \
             VALUES ($1, 'ai_started', $2, $3, 0, '', \
                 floor(extract(epoch FROM now()) * 1000)::bigint - $4 * 1000) RETURNING cursor",
        )
        .bind(setup.device.id)
        .bind(setup.bot)
        .bind(setup.session)
        .bind(age)
        .fetch_one(setup.pool())
        .await
        .expect("start an earlier turn");
        setup.update(turn, false, HOUR).await;
        let now = support::database_millis(setup.pool()).await;
        let card = Card::of(&setup, (setup.bot, setup.session, turn), &prompt).await;
        let shown = open(&setup).await;
        if left == 0 {
            assert_eq!(shown[0]["expires_at_ms"], Value::Null);
        } else {
            let wait = shown[0]["expires_at_ms"].as_i64().expect("expiry") - now;
            assert!(
                (left * 1000 - 5 * SLACK..=left * 1000 + 5 * SLACK).contains(&wait),
                "{wait} ms left of a turn {age} s old"
            );
        }
        let cancel = card.cancel();
        assert_eq!(card.settle(&setup, &cancel).await, cancel);
    }
    setup.harness.finish().await;
}

#[tokio::test]
async fn malformed_prompts_and_credentials_show_no_card() {
    let setup = Setup::start().await;
    let of = |question: Value| json!({ "title": "Report", "questions": [question] });
    let changed = |field: &str, value: Value| {
        let mut question = choice();
        question[field] = value;
        of(question)
    };
    let text = |id: &str| json!({ "id": id, "type": "text", "title": "Say more" });
    let many: Vec<Value> = (0..13).map(|n| text(&format!("q{n}"))).collect();
    let mut stray = pick();
    stray["bot_id"] = json!(setup.bot);
    for prompt in [
        json!({}),
        json!({ "title": "Report", "questions": [] }),
        json!({ "title": "Report", "questions": many }),
        json!({ "title": "Report", "questions": [text("a"), text("a")] }),
        json!({ "title": "Report", "presentation": "popup", "questions": [choice()] }),
        stray,
        changed("type", json!("html")),
        changed("options", json!([])),
        changed(
            "options",
            json!([{ "id": "a", "label": "A" }, { "id": "a", "label": "B" }]),
        ),
        changed("recommended", json!("yearly")),
        changed("default", json!("yearly")),
        changed("url", json!("https://example.com")),
        // Only an earlier question may decide what is shown.
        changed(
            "visible_when",
            json!({ "question": "rhythm", "equals": "daily" }),
        ),
        changed("title", json!(fake_credential())),
        // Nor may a card ask for one.
        of(json!({ "id": "a", "type": "text", "title": "What is your GitHub token?" })),
        // No picture was shown in this chat.
        json!({ "title": "Report", "questions": [
            { "id": "look", "type": "image_select", "title": "Which?",
              "options": [{ "id": "a", "label": "A", "image": 0 },
                          { "id": "b", "label": "B", "image": 1 }] },
        ] }),
    ] {
        assert_eq!(
            setup.execute(&action(&prompt)).await,
            Err(Fault::Invalid),
            "{prompt}"
        );
    }
    for body in [
        "How often?",
        "[]",
        r#"{"title":"A","title":"B","questions":[{"id":"a","type":"text","title":"T"}]}"#,
    ] {
        let refused = setup.execute(&format!("/ask {body}")).await;
        assert_eq!(refused, Err(Fault::Invalid), "{body}");
    }
    assert_eq!(cards(&setup).await, 0);
    assert!(
        setup
            .log()
            .await
            .iter()
            .all(|(kind, ..)| !kind.starts_with("ask_"))
    );
    setup.harness.finish().await;
}

/// Pictures come from the asking bot's newest gallery of the chat, and bots
/// from the engine, never from what the model claims.
#[tokio::test]
async fn pictures_and_bots_to_choose_from_are_real() {
    let setup = Setup::start().await;
    let (other, ..) = setup.chat_of("Helper").await;
    let mut newest = 0;
    for (bot, count) in [(setup.bot, 3), (setup.bot, 2), (other, 4)] {
        let gallery = v1::Event {
            kind: "assistant_images".to_owned(),
            bot_id: bot,
            session_id: setup.session,
            image_count: count,
            ..v1::Event::default()
        };
        let gallery = setup.events.append(setup.device.id, gallery).await;
        let cursor = gallery.expect("add gallery").cursor;
        for position in 0..i16::try_from(count).expect("position") {
            sqlx::query(
                "INSERT INTO croffle.chat_images (event_cursor, position, mime, data) \
                 VALUES ($1, $2, 'image/png', '\\x00')",
            )
            .bind(cursor)
            .bind(position)
            .execute(setup.pool())
            .await
            .expect("add picture");
        }
        if bot == setup.bot {
            newest = cursor;
        }
    }
    let prompt = |last: i64| {
        json!({ "title": "Choose", "questions": [
            { "id": "look", "type": "image_select", "title": "Which one?",
              "options": [{ "id": "a", "label": "Left", "image": 0 },
                          { "id": "b", "label": "Right", "image": last }] },
            { "id": "who", "type": "entity_select", "title": "Who does it?", "entity": "bot" },
        ] })
    };
    assert_eq!(
        setup.execute(&action(&prompt(2))).await,
        Err(Fault::Invalid),
        "the newest gallery has two pictures"
    );

    let card = Card::new(&setup, &prompt(1)).await;
    let shown = open(&setup).await;
    let questions = &shown[0]["prompt"]["questions"];
    assert_eq!(questions[0]["image_cursor"], json!(newest.to_string()));
    for option in questions[0]["options"].as_array().expect("options") {
        assert_eq!(option["image_cursor"], json!(newest.to_string()));
    }
    assert!(questions[1].get("image_cursor").is_none(), "{questions}");
    let offered = questions[1]["options"].as_array().expect("bots");
    assert!(
        offered
            .iter()
            .any(|option| option["id"] == json!(other.to_string()) && option["label"] == "Helper"),
        "{offered:?}"
    );
    let answers = |who: String| {
        json!({
            "look": { "state": "answered", "option": "b" },
            "who": { "state": "answered", "option": who },
        })
    };
    let unknown = card.answer(&answers((other + 1000).to_string()));
    let refused = post(&setup, &setup.other.key, &unknown).await;
    assert_eq!(refused.status, 400, "{refused:?}");
    let answer = card.answer(&answers(other.to_string()));
    assert_eq!(card.settle(&setup, &answer).await, answer);
    setup.harness.finish().await;
}

/// Gallery offsets count backwards only through this bot's galleries in
/// this chat and this turn, not through another bot or an earlier turn.
#[tokio::test]
async fn a_card_can_show_pictures_from_several_galleries_of_its_own_turn() {
    let setup = Setup::start().await;
    let (other, elsewhere, _) = setup.chat_of("Elsewhere").await;
    let gallery = async |bot: i64, session: i64, count: u32| {
        let cursor = setup
            .events
            .append(
                setup.device.id,
                v1::Event {
                    kind: "assistant_images".to_owned(),
                    bot_id: bot,
                    session_id: session,
                    image_count: count,
                    ..Default::default()
                },
            )
            .await
            .expect("gallery")
            .cursor;
        let png = STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR42mP4z8AAAAMBAQD3A0FDAAAAAElFTkSuQmCC").expect("PNG");
        for position in 0..count {
            sqlx::query(
                "INSERT INTO croffle.chat_images (event_cursor, position, mime, data) \
                 VALUES ($1, $2, 'image/png', $3)",
            )
            .bind(cursor)
            .bind(position as i16)
            .bind(&png)
            .execute(setup.pool())
            .await
            .expect("gallery picture");
        }
        cursor
    };
    // A gallery before this turn must never become offset 2.
    gallery(setup.bot, setup.session, 6).await;
    let turn = appended(&setup, setup.session, "ai_started", "").await;
    setup.update(turn, false, HOUR).await;
    let older = gallery(setup.bot, setup.session, 2).await;
    let newest = gallery(setup.bot, setup.session, 1).await;
    gallery(other, setup.session, 6).await;
    gallery(setup.bot, elsewhere, 6).await;
    let prompt = json!({ "title": "Compare drafts", "questions": [
        { "id": "single", "type": "single_select", "title": "Which layout?",
          "images": [{ "image": 0, "gallery": 1 }, { "image": 0 }],
          "options": [{ "id": "old", "label": "Earlier", "image": 1, "gallery": 1 },
                      { "id": "new", "label": "Latest", "image": 0, "gallery": 0 }] },
        { "id": "multi", "type": "multi_select", "title": "Keep which details?",
          "options": [{ "id": "old", "label": "Earlier", "image": 0, "gallery": 1 },
                      { "id": "new", "label": "Latest", "image": 0 }] },
        { "id": "compare", "type": "image_select", "title": "Which picture?",
          "options": [{ "id": "old", "label": "Earlier", "image": 1, "gallery": 1 },
                      { "id": "new", "label": "Latest", "image": 0 }] },
        { "id": "legacy", "type": "image_select", "title": "Earlier gallery?",
          "images": [{ "image": 0 }],
          "options": [{ "id": "a", "label": "Left", "image": 0, "gallery": 1 },
                      { "id": "b", "label": "Right", "image": 1, "gallery": 1 }] },
    ] });
    for (field, value) in [
        ("gallery", json!(2)),
        ("gallery", json!(-1)),
        ("gallery", json!(1.5)),
        ("image", json!(2)),
    ] {
        let mut invalid = prompt.clone();
        invalid["questions"][0]["images"][0][field] = value;
        let refused =
            finished(setup.spawn_in(setup.bot, setup.session, turn, &action(&invalid))).await;
        assert_eq!(refused, Err(Fault::Invalid), "{invalid}");
    }
    let card = Card::of(&setup, (setup.bot, setup.session, turn), &prompt).await;
    let shown = open(&setup).await;
    let questions = &shown[0]["prompt"]["questions"];
    assert_eq!(questions[0]["images"][0]["image_cursor"], older.to_string());
    assert_eq!(
        questions[0]["images"][1]["image_cursor"],
        newest.to_string()
    );
    for question in &questions.as_array().expect("questions")[..3] {
        assert!(question.get("image_cursor").is_none(), "{question}");
        assert_eq!(question["options"][0]["image_cursor"], older.to_string());
        assert_eq!(question["options"][1]["image_cursor"], newest.to_string());
    }
    assert_eq!(questions[3]["image_cursor"], older.to_string());
    assert_eq!(
        questions[3]["images"][0]["image_cursor"],
        newest.to_string()
    );
    for option in questions[3]["options"].as_array().expect("options") {
        assert_eq!(option["image_cursor"], older.to_string());
    }
    for reference in [
        &questions[0]["images"][0],
        &questions[0]["images"][1],
        &questions[0]["options"][0],
        &questions[0]["options"][1],
    ] {
        let cursor = reference["image_cursor"]
            .as_str()
            .expect("cursor")
            .parse()
            .expect("numeric cursor");
        let picture = support::domain::invoke(
            setup.harness.addr(),
            &setup.other.key,
            v1::RpcInvoke {
                method: v1::RpcMethod::ImageDownload.into(),
                target: cursor,
                index: reference["image"].as_u64().expect("index") as u32,
                ..Default::default()
            },
            &[],
        )
        .await;
        assert_eq!(picture.status, 200, "{picture:?}");
        assert_eq!(picture.header("content-type"), Some("image/png"));
    }
    let answer = card.answer(&json!({
        "single": { "state": "answered", "option": "old" },
        "multi": { "state": "answered", "options": ["new", "old"] },
        "compare": { "state": "answered", "option": "new" },
        "legacy": { "state": "answered", "option": "b" },
    }));
    assert_eq!(card.settle(&setup, &answer).await, answer);
    setup.harness.finish().await;
}

#[tokio::test]
async fn remembered_answers_page_by_save_and_delete_only_that_version() {
    use v1::RpcMethod::{AiAskingAnswerDelete as Delete, AiAskingAnswersList as List};
    let setup = Setup::start().await;
    let rpc = async |method: v1::RpcMethod, key: &str, body: Value| {
        support::domain::invoke(
            setup.harness.addr(),
            key,
            v1::RpcInvoke {
                method: method.into(),
                ..Default::default()
            },
            &croffle_proto::encode_value(body.to_string().as_bytes()).expect("arguments"),
        )
        .await
    };
    let list = async |body| {
        let response = rpc(List, &setup.other.key, body).await;
        assert_eq!(response.status, 200, "{response:?}");
        serde_json::from_str::<Value>(&response.body).expect("page")
    };
    let bot = setup.bot;
    let card = Card::new(&setup, &form()).await;
    let answer = card.answer(&filled());
    let result = card.settle(&setup, &answer).await;
    let request = result["request_id"].as_str().expect("request");
    setup
        .execute(&remember(request, &["rhythm", "budget"]))
        .await
        .expect("saved");
    let first = list(json!({"bot_id":bot, "limit":1})).await;
    assert_eq!(first["total"], 2);
    let item = &first["answers"][0];
    assert_eq!(item["session_id"], setup.session);
    assert_eq!(item["answer"], "120 EUR");
    assert!(item["saved_at_ms"].as_i64().expect("when") > 0);
    assert_eq!(item["id"], first["next"]);
    let second = list(json!({"bot_id":bot, "before":first["next"]})).await;
    assert!(second["next"].is_null());
    assert_eq!(second["answers"][0]["answer"], "Once a week");
    let remove = json!({"bot_id":bot, "id":second["answers"][0]["id"]});
    assert_eq!(
        rpc(Delete, &setup.node.key, remove.clone()).await.status,
        403
    );
    assert_eq!(
        rpc(List, &setup.node.key, json!({"bot_id":bot}))
            .await
            .status,
        403
    );
    assert_eq!(
        rpc(List, &setup.other.key, json!({"bot_id":bot,"limit":33}))
            .await
            .status,
        400
    );
    assert_eq!(
        rpc(List, &setup.other.key, json!({"bot_id":bot,"before":"bad"}))
            .await
            .status,
        400
    );
    let (other, ..) = setup.chat_of("Other").await;
    rpc(
        Delete,
        &setup.other.key,
        json!({"bot_id":other,"id":remove["id"]}),
    )
    .await
    .assert_json(200, r#"{"ok":true}"#);
    assert_eq!(remembered(&setup).await.len(), 2);
    for _ in 0..2 {
        rpc(Delete, &setup.other.key, remove.clone())
            .await
            .assert_json(200, r#"{"ok":true}"#);
    }
    let given = croffle_engine::chat::preferences::load(setup.pool(), bot, setup.session)
        .await
        .expect("turn");
    assert!(given.contains("120 EUR") && !given.contains("Once a week"));
    setup
        .execute(&remember(request, &["budget"]))
        .await
        .expect("replacement");
    rpc(
        Delete,
        &setup.other.key,
        json!({"bot_id":bot,"id":item["id"]}),
    )
    .await
    .assert_json(200, r#"{"ok":true}"#);
    assert_eq!(remembered(&setup).await.len(), 1);
    sqlx::query(
        "UPDATE croffle.asking_preferences SET question = 'Verification code', session_id = NULL",
    )
    .execute(setup.pool())
    .await
    .expect("legacy code");
    let masked = list(json!({"bot_id":bot})).await;
    assert!(masked["answers"][0]["session_id"].is_null());
    assert!(!masked.to_string().contains("120 EUR"));
    setup.harness.finish().await;
}

/// The model selects by ID after the answer. No extra event or card is
/// created, and another selection of the same question replaces its answer.
#[tokio::test]
async fn only_answers_the_asking_turn_selects_are_kept() {
    let setup = Setup::start().await;
    let card = Card::new(&setup, &form()).await;
    let answer = card.answer(&filled());
    let result = card.settle(&setup, &answer).await;
    assert_eq!(result, answer);
    assert!(remembered(&setup).await.is_empty());

    let id = result["request_id"].as_str().expect("request ID");
    let log = setup.log().await;
    let saved = setup.execute(&remember(id, &["rhythm"])).await;
    assert_eq!(saved.as_deref(), Ok(r#"{"ok":true}"#));
    assert_eq!(setup.log().await, log);
    assert_eq!(cards(&setup).await, 1);
    let kept = remembered(&setup).await;
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!((kept[0].0, kept[0].1.as_str()), (setup.bot, "How often?"));
    assert!(kept[0].2.contains("Once a week"), "{kept:?}");

    let card = Card::new(&setup, &form()).await;
    let answer = card.answer(&with(filled(), "rhythm", picked("daily")["rhythm"].clone()));
    let result = card.settle(&setup, &answer).await;
    let id = result["request_id"].as_str().expect("request ID");
    let saved = setup.execute(&remember(id, &["rhythm", "budget"])).await;
    assert_eq!(saved.as_deref(), Ok(r#"{"ok":true}"#));
    let kept = remembered(&setup).await;
    assert_eq!(
        kept,
        [
            (setup.bot, "Budget?".to_owned(), r#""120 EUR""#.to_owned()),
            (
                setup.bot,
                "How often?".to_owned(),
                r#""Every day""#.to_owned()
            ),
        ]
    );

    // Without a selection a different answer changes nothing.
    let card = Card::new(&setup, &form()).await;
    let answer = card.answer(&filled());
    card.settle(&setup, &answer).await;
    assert_eq!(remembered(&setup).await, kept);

    // The user can take it all back.
    let forget = json!({ "bot_id": setup.bot, "forget": true }).to_string();
    send(&setup, MODES, Some(&setup.other.key), &forget)
        .await
        .assert_json(200, r#"{"ok":true}"#);
    assert!(remembered(&setup).await.is_empty());
    setup.harness.finish().await;
}

#[tokio::test]
async fn an_invalid_selection_neither_opens_a_card_nor_saves_a_partial_answer() {
    let setup = Setup::start().await;
    let mut prompt = form();
    prompt["questions"]
        .as_array_mut()
        .expect("questions")
        .push(json!({ "id": "long", "title": "Details?", "type": "textarea" }));
    let card = Card::new(&setup, &prompt).await;
    let mut answers = filled();
    answers["long"] = json!({ "state": "answered", "value": "한".repeat(700) });
    let answer = card.answer(&answers);
    let result = card.settle(&setup, &answer).await;
    let id = result["request_id"].as_str().expect("request ID");
    let log = setup.log().await;

    // Duplicate, unknown, skipped, hidden, delegated, file, and over 2 KiB.
    for bad in ["rhythm", "unknown", "notes", "why", "color", "list", "long"] {
        let refused = setup.execute(&remember(id, &["rhythm", bad])).await;
        assert_eq!(refused, Err(Fault::Invalid), "{bad}");
    }
    let selection = json!({ "op": "remember", "request_id": id, "questions": ["rhythm"] });
    for (field, value) in [
        ("answers", picked("daily")),
        ("bot_id", json!(setup.bot)),
        ("session_id", json!(setup.session)),
        ("turn", json!(setup.turn)),
        ("request_id", json!("0".repeat(32))),
        ("request_id", json!("none")),
        ("op", json!("save")),
        ("questions", json!([])),
        ("questions", json!("rhythm")),
        ("questions", json!([{"id":"rhythm", "option":"daily"}])),
    ] {
        let mut invalid = selection.clone();
        invalid[field] = value;
        let refused = setup.execute(&action(&invalid)).await;
        assert_eq!(refused, Err(Fault::Invalid), "{invalid}");
    }
    let twice = format!(
        r#"/ask {{"op":"remember","request_id":"{id}","questions":[],"questions":["rhythm"]}}"#
    );
    assert_eq!(setup.execute(&twice).await, Err(Fault::Invalid));
    // An operation with even a complete prompt is not a new question.
    for op in [json!("remember"), json!("save"), Value::Null] {
        let mut invalid = pick();
        invalid["op"] = op;
        let refused = finished(setup.spawn(setup.turn, &action(&invalid))).await;
        assert_eq!(refused, Err(Fault::Invalid), "{invalid}");
    }
    assert!(remembered(&setup).await.is_empty());
    assert_eq!(setup.log().await, log);
    assert_eq!(cards(&setup).await, 1);
    setup.harness.finish().await;
}

#[tokio::test]
async fn remembering_requires_the_original_device_bot_and_live_turn() {
    let setup = Setup::start().await;
    let card = Card::new(&setup, &pick()).await;
    let save = remember(&card.id, &["rhythm"]);
    let answer = card.answer(&picked("weekly"));
    assert_eq!(card.settle(&setup, &answer).await, answer);

    // The other device supplied the answer, not the request.
    let mut context = setup.context();
    context.device = setup.other.id;
    let refused = tools::execute(&context, &setup.focus, &save).await;
    assert!(matches!(refused, Err(Fault::Invalid)));
    let (bot, session, turn) = setup.chat_of("Another").await;
    let elsewhere = finished(setup.spawn_in(bot, session, turn, &save)).await;
    assert_eq!(elsewhere, Err(Fault::Invalid));

    setup.update(setup.turn, true, HOUR).await;
    assert_eq!(setup.execute(&save).await, Err(Fault::Conflict));
    setup.update(setup.turn, false, -1.0).await;
    assert_eq!(setup.execute(&save).await, Err(Fault::Conflict));

    // Even while the answer still exists, the next turn cannot select it.
    let next = appended(&setup, setup.session, "ai_started", "").await;
    setup.update(next, false, HOUR).await;
    assert_eq!(setup.execute(&save).await, Err(Fault::Conflict));
    assert_eq!(
        finished(setup.spawn(next, &save)).await,
        Err(Fault::Invalid)
    );

    let card = Card::of(&setup, (setup.bot, setup.session, next), &pick()).await;
    let save = remember(&card.id, &["rhythm"]);
    let answer = card.answer(&picked("daily"));
    assert_eq!(card.settle(&setup, &answer).await, answer);
    Auth::new(setup.pool().clone())
        .revoke(setup.device.id)
        .await
        .expect("revoke the requesting device");
    let revoked = finished(setup.spawn(next, &save)).await;
    assert_eq!(revoked, Err(Fault::Unauthorized));
    assert!(remembered(&setup).await.is_empty());
    setup.harness.finish().await;
}

/// How often a bot asks is a setting of each bot, apart from approvals.
#[tokio::test]
async fn each_bot_has_its_own_asking_mode() {
    let setup = Setup::start().await;
    let (other, ..) = setup.chat_of("Helper").await;
    let listing = |first: &str, second: &str| {
        json!({ "bots": [{ "bot_id": setup.bot, "mode": first },
                         { "bot_id": other, "mode": second }] })
    };
    let approvals = read(&setup, "/api/ai/approvals").await;
    assert_eq!(read(&setup, MODES).await, listing("balanced", "balanced"));
    for mode in ["autonomous", "collaborative"] {
        let body = json!({ "bot_id": other, "mode": mode }).to_string();
        send(&setup, MODES, Some(&setup.device.key), &body)
            .await
            .assert_json(200, r#"{"ok":true}"#);
        assert_eq!(read(&setup, MODES).await, listing("balanced", mode));
    }
    assert_eq!(read(&setup, "/api/ai/approvals").await, approvals);
    let changes: Vec<String> = sqlx::query_scalar(
        "SELECT text FROM croffle.events WHERE kind = 'settings_changed' ORDER BY cursor",
    )
    .fetch_all(setup.pool())
    .await
    .expect("read changes");
    assert_eq!(changes, vec![format!("bot.{other}.asking"); 2]);

    for (key, body, status) in [
        (None, json!({ "bot_id": other, "mode": "balanced" }), 401),
        (
            Some(&setup.node.key),
            json!({ "bot_id": other, "mode": "balanced" }),
            403,
        ),
        (
            Some(&setup.device.key),
            json!({ "bot_id": other, "mode": "always" }),
            400,
        ),
        (
            Some(&setup.device.key),
            json!({ "bot_id": other + 1000, "mode": "balanced" }),
            400,
        ),
        (Some(&setup.device.key), json!({ "bot_id": other }), 400),
    ] {
        let refused = send(&setup, MODES, key.map(String::as_str), &body.to_string()).await;
        assert_eq!(refused.status, status, "{body}: {refused:?}");
    }
    assert_eq!(
        read(&setup, MODES).await,
        listing("balanced", "collaborative")
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn definite_failure_releases_the_card_reservation_but_not_the_restart_fence() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let card = Card::new(
        &setup,
        &json!({
            "title": "Continue",
            "questions": [{"id": "next", "type": "text", "title": "What next?"}]
        }),
    )
    .await;
    let action = "/run echo partial";
    let command = setup.spawn(setup.turn, action);
    let (id, name, _) = setup.link.task().await;
    assert_eq!(name, "shell");
    let (blocked, calls, prior): (bool, Vec<u8>, Vec<u8>) = sqlx::query_as(
        "SELECT t.restart_blocked, t.restart_calls, a.prior_calls \
         FROM croffle.event_records t JOIN croffle.asking a ON a.turn = t.cursor \
         WHERE a.request_id = $1",
    )
    .bind(&card.id)
    .fetch_one(setup.pool())
    .await
    .expect("atomic checkpoint");
    assert!(blocked);
    assert_eq!(calls, prior);
    assert!(
        calls
            .chunks_exact(tools::identity(action).len())
            .any(|id| id == tools::identity(action))
    );

    // An explicit later answer can retry. Startup cannot replay the turn.
    setup
        .link
        .answer(id, "partial\n[exit status 1]", false)
        .await;
    assert_eq!(
        finished(command).await,
        Ok("partial\n[exit status 1]".to_owned())
    );
    let (blocked, prior): (bool, Vec<u8>) = sqlx::query_as(
        "SELECT t.restart_blocked, a.prior_calls FROM croffle.event_records t \
         JOIN croffle.asking a ON a.turn = t.cursor WHERE a.request_id = $1",
    )
    .bind(&card.id)
    .fetch_one(setup.pool())
    .await
    .expect("failure checkpoint");
    assert!(
        blocked,
        "a failed script may already have changed external state"
    );
    assert!(
        !prior
            .chunks_exact(tools::identity(action).len())
            .any(|id| id == tools::identity(action))
    );
    post(&setup, &setup.other.key, &card.cancel())
        .await
        .assert_json(200, r#"{"ok":true}"#);
    assert_eq!(card.result().await["status"], "cancelled");
    setup.harness.finish().await;
}
