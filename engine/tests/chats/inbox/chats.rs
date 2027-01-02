//! Chat projection through the authenticated feed, including the visibility
//! and expiry rules that a plain event-log preview cannot enforce.

use croffle_engine::db;
use croffle_engine::events::Events;
use croffle_proto::v1;
use serde_json::{Value, json};

use super::{INBOX, create_chat, event, only, poll, turn};
use crate::support::accounts::Device;
use crate::support::{Harness, TestDb, TestServer};

fn entry<'a>(feed: &'a Value, kind: &str) -> &'a Value {
    feed["items"]
        .as_array()
        .expect("inbox")
        .iter()
        .find(|item| item["kind"] == kind)
        .expect("activity of this kind")
}

async fn running(h: &Harness, session: i64, start: i64) {
    sqlx::query(
        "UPDATE croffle.sessions SET ai_turn = $2, lease = nextval('croffle.session_leases'), \
             lease_expires = now() + interval '1 hour' WHERE id = $1",
    )
    .bind(session)
    .bind(start)
    .execute(&h.pool)
    .await
    .expect("lease turn");
}

/// Stores a request to approve `action`, typed by the user without a `turn`.
async fn approval(
    h: &Harness,
    d: &Device,
    (session, bot): (i64, i64),
    turn: Option<i64>,
    action: &str,
) -> (i64, i64) {
    // Not through the event log, which refuses a credential by itself.
    sqlx::query_as(
        "WITH a AS ( \
             INSERT INTO croffle.approvals (session_id, requested_by, action, ai_turn) \
             VALUES ($1, $2, $3, $4) RETURNING id \
         ) INSERT INTO croffle.events (actor_id, session_id, bot_id, kind, text, approval_id) \
         SELECT $2, $1, $5, 'approval_requested', $3, id FROM a RETURNING approval_id, cursor",
    )
    .bind(session)
    .bind(d.number)
    .bind(action)
    .bind(turn)
    .bind(bot)
    .fetch_one(&h.pool)
    .await
    .expect("request an approval")
}

/// Stores the open card `id` of `turn` and its event.
async fn ask(h: &Harness, d: &Device, (session, bot): (i64, i64), turn: i64, id: &str) {
    sqlx::query(
        "INSERT INTO croffle.asking \
            (request_id, session_id, bot_id, turn, requested_by, title, prompt, expires_at) \
         VALUES ($1, $2, $3, $4, $5, 'Color', $6, now() + interval '5 minutes')",
    )
    .bind(id)
    .bind(session)
    .bind(bot)
    .bind(turn)
    .bind(d.number)
    .bind(r#"{"questions":[{"title":"Which private color?"}]}"#)
    .execute(&h.pool)
    .await
    .expect("question");
    event(h, d, session, bot, "ask_requested", id).await;
}

#[tokio::test]
async fn only_the_latest_visible_outcome_per_chat_and_schedule_is_previewed() {
    let h = Harness::start().await;
    let d = Device::owner(&h).await;
    let (_, lead) = create_chat(&d, "Scout").await;
    let (_, bot) = create_chat(&d, "Atlas").await;
    let group: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, members, title) \
         VALUES ($1, false, ARRAY[$1::bigint,$2::bigint], 'Project') RETURNING id",
    )
    .bind(lead)
    .bind(bot)
    .fetch_one(&h.pool)
    .await
    .expect("group");
    let send = async |member, kind, text: &str| event(&h, &d, group, member, kind, text).await;
    for kind in ["scheduled", "check_back"] {
        let cause = send(bot, kind, "private note").await;
        send(bot, "ai_started", &cause.to_string()).await;
        // Sending a notice splits the reply like any tool. One that arrives
        // meanwhile does not, nor does bringing in members, which the chat
        // does not show.
        send(bot, "ai_boundary", "11").await;
        send(bot, "notice_sent", "private fact").await;
        send(bot, "ai_boundary", "21").await;
        send(bot, "notice", "private fact").await;
        send(bot, "ai_tool", &format!("/room call {lead}")).await;
        send(bot, "result", "ok").await;
        send(bot, "assistant", "Told them. Scheduled result").await;
    }
    let user = send(lead, "user", "For both").await;
    send(lead, "ai_started", &user.to_string()).await;
    send(bot, "ai_started", &user.to_string()).await;
    send(bot, "ai_boundary", "8").await;
    send(bot, "ai_tool", "private tool").await;
    send(lead, "assistant", "Earlier answer").await;
    send(bot, "assistant_part", "Working. **Finished ").await;
    let last = send(bot, "assistant", "[here](https://example.com)**").await;
    for trigger in ["channel", "assignment", "bot_message", "notice"] {
        let cause = send(bot, trigger, "private trigger").await;
        send(bot, "ai_started", &cause.to_string()).await;
        send(bot, "assistant", "private output").await;
    }
    send(bot, "ai_started", "").await;
    send(bot, "ai_cancelled", "").await;
    send(bot, "ai_started", "").await;
    send(bot, "assistant", "   ").await;
    let feed = d.get(INBOX).await;
    assert_eq!(feed["items"].as_array().expect("inbox").len(), 2);
    let reply = entry(&feed, "reply");
    assert_eq!(reply["session"], group.to_string());
    assert_eq!(reply["cursor"], last.to_string());
    assert_eq!(reply["title"], "Project · Atlas");
    assert_eq!(reply["chat"], "Project");
    assert_eq!(
        reply["sender"],
        json!({"kind":"bot", "id":bot.to_string(), "name":"Atlas"})
    );
    assert_eq!(reply["body"], "Finished here");
    assert_eq!(reply["count"], 2);
    assert_eq!(reply["unread"], 2);
    let scheduled = entry(&feed, "scheduled");
    assert_eq!(scheduled["body"], "Scheduled result");
    assert_eq!(scheduled["count"], 2);
    assert_eq!(scheduled["unread"], 2);
    assert!(!feed.to_string().contains("private"));

    // Mark all read, then only the schedule has something new.
    d.post(INBOX, &json!({"read":[reply["id"], scheduled["id"]]}))
        .await;
    let feed = d.get(INBOX).await;
    for kind in ["reply", "scheduled"] {
        assert_eq!(entry(&feed, kind)["read"], true);
        assert_eq!(entry(&feed, kind)["count"], 2);
        assert_eq!(entry(&feed, kind)["unread"], 0);
    }
    let cause = send(bot, "scheduled", "private note").await;
    send(bot, "ai_started", &cause.to_string()).await;
    send(bot, "assistant", "Next result").await;
    let feed = d.get(INBOX).await;
    assert_eq!(entry(&feed, "reply")["unread"], 0);
    assert_eq!(entry(&feed, "scheduled")["count"], 3);
    assert_eq!(entry(&feed, "scheduled")["unread"], 1);
    h.finish().await;
}

/// Calls may overlap, so an outcome can follow the mark of a call that was
/// refused without an event. It belongs to an earlier call and splits nothing.
#[tokio::test]
async fn the_outcome_of_an_earlier_call_does_not_split_a_reply() {
    let h = Harness::start().await;
    let d = Device::owner(&h).await;
    let (session, bot) = create_chat(&d, "Scout").await;
    let send = async |kind, text: &str| event(&h, &d, session, bot, kind, text).await;
    send("user", "Question").await;
    send("ai_started", "").await;
    let call = send("ai_tool", "/nodes list").await;
    send("ai_boundary", "5").await;
    let outcome = v1::Event {
        kind: "result".to_owned(),
        bot_id: bot,
        session_id: session,
        text: "ok".to_owned(),
        call_id: call,
        ..v1::Event::default()
    };
    Events::new(h.pool.clone())
        .append(d.number, outcome)
        .await
        .expect("append the outcome");
    send("assistant", "Hello there").await;
    let feed = d.get(INBOX).await;
    assert_eq!(entry(&feed, "reply")["body"], "Hello there");
    h.finish().await;
}

#[tokio::test]
async fn inbox_renders_chat_links_once_without_rewriting_messages_or_approval_actions() {
    let h = Harness::start().await;
    let d = Device::owner(&h).await;
    let (session, bot) = create_chat(&d, "Scout").await;
    sqlx::query("UPDATE croffle.sessions SET title = $2 WHERE id = $1")
        .bind(session)
        .bind(croffle_engine_records::chat::tree::NEW_CHAT)
        .execute(&h.pool)
        .await
        .expect("use the first message title");
    let raw_title = format!("#[42:%23%5B7:Nested%5D] #[8:{}] tail", "%40".repeat(40));
    let chat = format!("##[7:Nested] #{} tail", "@".repeat(40));
    let first = event(&h, &d, session, bot, "user", &raw_title).await;
    let start = event(&h, &d, session, bot, "ai_started", "").await;
    running(&h, session, start).await;
    event(&h, &d, session, bot, "assistant_part", "**#[42:%23%5B7:").await;
    event(
        &h,
        &d,
        session,
        bot,
        "assistant",
        "Nested%5D]** #[8:%25%5B%5D%40%23]",
    )
    .await;
    let id = "c".repeat(32);
    ask(&h, &d, (session, bot), start, &id).await;
    let question = format!("{}#[42:제목]", "가".repeat(118));
    let prompt = json!({"questions":[{"title":question}]});
    sqlx::query("UPDATE croffle.asking SET prompt = $2 WHERE request_id = $1")
        .bind(&id)
        .bind(prompt.to_string())
        .execute(&h.pool)
        .await
        .expect("question with a link at the preview limit");
    let action = "/run echo #[42:%2523]";
    approval(&h, &d, (session, bot), None, action).await;

    let feed = d.get(INBOX).await;
    assert_eq!(entry(&feed, "reply")["body"], "##[7:Nested] #%[]@#");
    assert_eq!(
        entry(&feed, "question")["body"],
        format!("{}#제", "가".repeat(118))
    );
    assert_eq!(entry(&feed, "question")["target"], id);
    assert_eq!(entry(&feed, "approval")["action"], action);
    for kind in ["reply", "question", "approval"] {
        assert_eq!(entry(&feed, kind)["chat"], chat);
        assert_eq!(entry(&feed, kind)["title"], format!("{chat} · Scout"));
    }
    let stored: String = sqlx::query_scalar("SELECT text FROM croffle.events WHERE cursor = $1")
        .bind(first)
        .fetch_one(&h.pool)
        .await
        .expect("stored first message");
    assert_eq!(stored, raw_title);
    let stored_prompt: String =
        sqlx::query_scalar("SELECT prompt FROM croffle.asking WHERE request_id = $1")
            .bind(&id)
            .fetch_one(&h.pool)
            .await
            .expect("stored prompt");
    assert_eq!(
        serde_json::from_str::<Value>(&stored_prompt).expect("prompt"),
        prompt
    );
    let explicit = "#[42:%2523]";
    sqlx::query("UPDATE croffle.sessions SET title = $2 WHERE id = $1")
        .bind(session)
        .bind(explicit)
        .execute(&h.pool)
        .await
        .expect("an explicit title stays literal");
    let renamed = d.get(INBOX).await;
    for kind in ["reply", "question", "approval"] {
        assert_eq!(entry(&renamed, kind)["chat"], explicit);
        assert_eq!(
            entry(&renamed, kind)["title"],
            format!("{explicit} · Scout")
        );
    }
    h.finish().await;
}

#[tokio::test]
async fn a_question_is_addressable_until_answered_and_a_stop_invalidates_the_poll() {
    let h = Harness::start().await;
    let d = Device::owner(&h).await;
    let (session, bot) = create_chat(&d, "Scout").await;
    event(&h, &d, session, bot, "user", "Question").await;
    let start = event(&h, &d, session, bot, "ai_started", "").await;
    running(&h, session, start).await;
    let id = "a".repeat(32);
    sqlx::query(
        "INSERT INTO croffle.asking \
            (request_id, session_id, bot_id, turn, requested_by, title, prompt, created_at, expires_at) \
         VALUES ($1, $2, $3, $4, $5, 'Color', $6, now() - interval '1 minute', now() + interval '5 minutes')",
    )
    .bind(&id)
    .bind(session)
    .bind(bot)
    .bind(start)
    .bind(d.number)
    .bind(r#"{"questions":[{"title":"Which **color**?","description":"private"}]}"#)
    .execute(&h.pool)
    .await
    .expect("question");
    let cursor = event(&h, &d, session, bot, "ask_requested", &id).await;
    let response = d.read(INBOX).await;
    let question = only(&response);
    assert_eq!(question["target"], id);
    assert_eq!(question["cursor"], cursor.to_string());
    assert_eq!(question["body"], "Which color?");
    assert_eq!(question["pending"], true);
    d.post(INBOX, &json!({"read":[question["id"]]})).await;
    let read = d.read(INBOX).await;
    assert_eq!(only(&read)["pending"], true);
    sqlx::query("UPDATE croffle.sessions SET cancel_requested = true WHERE id = $1")
        .bind(session)
        .execute(&h.pool)
        .await
        .expect("stop");
    poll(&d, read.header("etag").expect("etag"))
        .await
        .assert_json(200, r#"{"items":[]}"#);
    sqlx::query("UPDATE croffle.sessions SET cancel_requested = false WHERE id = $1")
        .bind(session)
        .execute(&h.pool)
        .await
        .expect("resume fixture");
    sqlx::query("UPDATE croffle.asking SET expires_at = now() - interval '1 second'")
        .execute(&h.pool)
        .await
        .expect("deadline");
    assert_eq!(d.get(INBOX).await, json!({"items":[]}));
    sqlx::query(
        "UPDATE croffle.asking SET status = 'answered', answers = 'private', \
             closed_at = now() - interval '2 seconds'",
    )
    .execute(&h.pool)
    .await
    .expect("answered before deadline");
    let answered = only(&d.read(INBOX).await);
    assert_eq!(answered["id"], question["id"]);
    assert_eq!(answered["read"], true);
    assert_eq!(answered["pending"], false);
    assert!(!answered.to_string().contains("private"));
    h.finish().await;
}

#[tokio::test]
async fn a_question_without_a_deadline_stays_in_inbox_after_its_turn() {
    let h = Harness::start().await;
    let d = Device::owner(&h).await;
    let (session, bot) = create_chat(&d, "Scout").await;
    let start = event(&h, &d, session, bot, "ai_started", "").await;
    let id = "e".repeat(32);
    ask(&h, &d, (session, bot), start, &id).await;
    sqlx::query("UPDATE croffle.asking SET expires_at = NULL WHERE request_id = $1")
        .bind(&id)
        .execute(&h.pool)
        .await
        .expect("untimed card");
    event(&h, &d, session, bot, "assistant", "").await;
    let question = only(&d.read(INBOX).await);
    assert_eq!(question["target"], id);
    assert_eq!(question["pending"], true);
    h.finish().await;
}

/// Work for another bot shows nothing here but what waits for the user.
#[tokio::test]
async fn a_question_of_any_turn_is_listed() {
    let h = Harness::start().await;
    let d = Device::owner(&h).await;
    let (session, bot) = create_chat(&d, "Scout").await;
    for (index, cause) in ["assignment", "bot_message", "notice", "scheduled"]
        .into_iter()
        .enumerate()
    {
        let cause = event(&h, &d, session, bot, cause, "internal").await;
        let start = event(&h, &d, session, bot, "ai_started", &cause.to_string()).await;
        running(&h, session, start).await;
        let id = index.to_string().repeat(32);
        ask(&h, &d, (session, bot), start, &id).await;
        let question = only(&d.read(INBOX).await);
        assert_eq!(question["target"], id);
        assert_eq!(question["body"], "Which private color?");
        assert_eq!(question["session"], session.to_string());
    }
    h.finish().await;
}

#[tokio::test]
async fn upgrade_retires_the_picker_but_keeps_the_account_grants_and_history() {
    let db = TestDb::create().await;
    let pool = db.pool().await;
    db::migrator()
        .run_to(114, pool.raw())
        .await
        .expect("last schema with account choices");
    let server = TestServer::start(pool.clone()).await;
    let h = Harness { db, pool, server };
    // Seed the old device schema, not the current link protocol.
    let key = "de".repeat(32);
    let number = sqlx::query_scalar(
        "INSERT INTO croffle.devices (kind, key_hash) \
         VALUES ('device', sha256(decode($1, 'hex'))) RETURNING id",
    )
    .bind(&key)
    .fetch_one(&h.pool)
    .await
    .expect("legacy device");
    let d = Device::authenticated(h.addr(), number, key).await;
    // This engine writes bots and events only to its own schema.
    let (bot, session): (i64, i64) = sqlx::query_as(
        "WITH bot AS ( \
             INSERT INTO croffle.bots (name, created_by) VALUES ('Scout', $1) RETURNING id \
         ) INSERT INTO croffle.sessions (bot_id) SELECT id FROM bot RETURNING bot_id, id",
    )
    .bind(d.number)
    .fetch_one(&h.pool)
    .await
    .expect("add a bot");
    let old_event = async |session: i64, bot: i64, kind: &str, text: &str| -> i64 {
        sqlx::query_scalar(
            "INSERT INTO croffle.events (actor_id, kind, bot_id, session_id, approval_id, text) \
             VALUES ($1, $2, $3, $4, 0, $5) RETURNING cursor",
        )
        .bind(d.number)
        .bind(kind)
        .bind(bot)
        .bind(session)
        .bind(text)
        .fetch_one(&h.pool)
        .await
        .expect("add an event")
    };
    old_event(session, bot, "user", "Find mail").await;
    let start = old_event(session, bot, "ai_started", "").await;
    running(&h, session, start).await;
    let asked = old_event(0, 0, "settings_changed", "integration_choices").await;
    let id = "b".repeat(32);
    sqlx::query(
        "WITH profile AS ( \
             INSERT INTO croffle.integration_profiles (id, name, provider, generation, user_id) \
             VALUES (repeat('a',32), 'private profile', 'composio', repeat('c',64), 'test') RETURNING id \
         ) INSERT INTO croffle.integration_accounts \
             (id, profile_id, app, label, status, bot_ids, confirm_bot_ids, generation, connection_id) \
         SELECT 'app_' || repeat('a',32), id, 'gmail', 'private account', 'connected', \
             ARRAY[$1::bigint], ARRAY[$1::bigint], repeat('d',64), 'example' FROM profile",
    )
    .bind(bot)
    .execute(&h.pool)
    .await
    .expect("one account needing confirmation");
    sqlx::query(
        "INSERT INTO croffle.integration_choices \
            (id, session_id, bot_id, turn, requested_by, app, suggested, multiple, asked) \
         VALUES ($1, $2, $3, $4, $5, 'gmail', 'app_' || repeat('a',32), false, $6)",
    )
    .bind(&id)
    .bind(session)
    .bind(bot)
    .bind(start)
    .bind(d.number)
    .bind(asked)
    .execute(&h.pool)
    .await
    .expect("ask which account");

    db::migrate(&h.pool).await.expect("upgrade");
    assert_eq!(d.get(INBOX).await, json!({"items":[]}));
    assert_eq!(d.read("/api/integrations/choices").await.status, 404);
    let accounts = d.get("/api/integrations").await;
    let account = &accounts["accounts"][0];
    assert_eq!(account["id"], format!("app_{}", "a".repeat(32)));
    assert_eq!(account["bot_ids"], json!([bot]));
    assert_eq!(account["status"], "connected");
    assert!(account.get("confirm_bot_ids").is_none());
    let history: String = sqlx::query_scalar("SELECT text FROM croffle.events WHERE cursor = $1")
        .bind(asked)
        .fetch_one(&h.pool)
        .await
        .expect("retained event");
    assert_eq!(history, "integration_choices");
    h.finish().await;
}

#[tokio::test]
async fn a_channel_can_surface_only_what_waits_without_its_name_or_words() {
    let h = Harness::start().await;
    let d = Device::owner(&h).await;
    let (_, bot) = create_chat(&d, "Scout").await;
    let session: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, channel_only, title) \
         VALUES ($1, false, true, 'private channel') RETURNING id",
    )
    .bind(bot)
    .fetch_one(&h.pool)
    .await
    .expect("channel");
    event(&h, &d, session, bot, "ai_started", "").await;
    event(&h, &d, session, bot, "assistant", "private answer").await;
    let start = event(&h, &d, session, bot, "ai_started", "").await;
    running(&h, session, start).await;
    let (approval, _) = approval(&h, &d, (session, bot), Some(start), "private action").await;
    let response = d.read(INBOX).await;
    let card = only(&response);
    assert_eq!(card["kind"], "approval");
    assert_eq!(card["target"], approval.to_string());
    assert_eq!(card["session"], "0");
    assert_eq!(card["pending"], true);
    for field in ["sender", "chat", "action"] {
        assert_eq!(card[field], Value::Null);
    }
    assert!(!response.body.contains("private"));

    let id = "c".repeat(32);
    ask(&h, &d, (session, bot), start, &id).await;
    let response = d.read(INBOX).await;
    let feed: Value = serde_json::from_str(&response.body).expect("feed");
    let question = entry(&feed, "question");
    assert_eq!(question["target"], id);
    assert_eq!(question["session"], "0");
    assert_eq!(question["pending"], true);
    assert_eq!(question["body"], "Answer the question.");
    for field in ["sender", "chat", "action"] {
        assert_eq!(question[field], Value::Null);
    }
    assert!(!response.body.contains("private"));
    // Once answered there is nothing left to open.
    sqlx::query("UPDATE croffle.asking SET status = 'answered', closed_at = now()")
        .execute(&h.pool)
        .await
        .expect("answer");
    let response = d.read(INBOX).await;
    assert_eq!(only(&response)["kind"], "approval");
    sqlx::query(
        "UPDATE croffle.sessions SET lease_expires = now() - interval '1 minute' WHERE id = $1",
    )
    .bind(session)
    .execute(&h.pool)
    .await
    .expect("lease lost");
    poll(&d, response.header("etag").expect("etag"))
        .await
        .assert_json(200, r#"{"items":[]}"#);
    h.finish().await;
}

#[tokio::test]
async fn a_pending_approval_brings_its_whole_action_to_the_feed_and_to_no_alert() {
    let h = Harness::start().await;
    let d = Device::owner(&h).await;
    let chat = create_chat(&d, "Scout").await;
    let action = "/run cd site &&\n  make   deploy  # \u{200b}now";
    let (id, cursor) = approval(&h, &d, chat, None, action).await;
    let response = d.read(INBOX).await;
    let card = only(&response);
    assert_eq!(card["target"], id.to_string());
    assert_eq!(card["pending"], true);
    assert_eq!(card["action"], action);
    assert_eq!(card["body"], "Review the approval request.");
    let alert = d
        .post(
            "/api/notifications/preview",
            &json!({"cursor":cursor.to_string()}),
        )
        .await;
    assert_eq!(alert["approval"], true);
    assert!(!alert.to_string().contains("deploy"));

    // A read is no decision: the action stays until there is one.
    d.post(INBOX, &json!({"read":[card["id"]]})).await;
    let read = only(&d.read(INBOX).await);
    assert_eq!(read["unread"], 0);
    assert_eq!(read["action"], action);
    sqlx::query(
        "UPDATE croffle.approvals SET state = 'approved', decided_by = $2, decided_at = now() \
         WHERE id = $1",
    )
    .bind(id)
    .bind(d.number)
    .execute(&h.pool)
    .await
    .expect("approve");
    let decided = only(&d.read(INBOX).await);
    assert_eq!(decided["pending"], false);
    assert_eq!(decided["action"], Value::Null);

    let longest = format!("/run {}", "é".repeat(1995));
    let too_long = format!("{longest}!");
    let secret = format!("/run login ghp_{}", "a1B2".repeat(9));
    for (action, shown) in [
        (&longest, json!(longest)),
        (&too_long, Value::Null),
        (&secret, Value::Null),
    ] {
        let (id, _) = approval(&h, &d, chat, None, action).await;
        let target = json!(id.to_string());
        let feed = d.get(INBOX).await;
        let card = feed["items"]
            .as_array()
            .expect("inbox")
            .iter()
            .find(|item| item["target"] == target)
            .expect("the request");
        assert_eq!(card["pending"], true);
        assert_eq!(card["action"], shown);
    }
    h.finish().await;
}

#[tokio::test]
async fn only_a_matching_success_clears_a_failure_and_another_attempt_is_new() {
    let h = Harness::start().await;
    let d = Device::owner(&h).await;
    let (session, bot) = create_chat(&d, "Scout").await;
    let failed = turn(&h, &d, (session, bot), "ai_failed", "interrupted").await;
    for (kind, result) in [("scheduled", "assistant"), ("assignment", "ai_failed")] {
        let cause = event(&h, &d, session, bot, kind, "trigger").await;
        event(&h, &d, session, bot, "ai_started", &cause.to_string()).await;
        event(&h, &d, session, bot, result, "unavailable").await;
    }
    let feed = d.get(INBOX).await;
    let task = entry(&feed, "failure");
    assert_eq!(task["cursor"], failed.to_string());
    assert_eq!(task["pending"], true);
    turn(&h, &d, (session, bot), "assistant", "Success").await;
    assert_eq!(entry(&d.get(INBOX).await, "failure")["pending"], false);
    let next = turn(&h, &d, (session, bot), "ai_failed", "limited").await;
    let feed = d.get(INBOX).await;
    let task = entry(&feed, "failure");
    assert_eq!(task["cursor"], next.to_string());
    assert_eq!(task["pending"], true);
    h.finish().await;
}
