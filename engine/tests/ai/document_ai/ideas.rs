//! A suggestion isn't authority. Only a paired device can spend a current
//! one, and its confirmation, not the model's text, defines the work.

use super::*;
use crate::support::request;
use croffle_engine::chat::schedule;

const DREAMS: &str = "/api/ai/dreams";
const IDEA: &str = "Prepare release notes?";
const OTHER: &str = "Review the queue?";

async fn publish(env: &Env, bot: i64, ideas: &[&str], minutes: i32) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO croffle.dream_reviews (bot_id, ideas, ideas_until) \
         VALUES ($1, $2, now() + make_interval(mins => $3)) ON CONFLICT (workspace_id, bot_id) \
         DO UPDATE SET ideas = excluded.ideas, ideas_until = excluded.ideas_until \
         RETURNING floor(extract(epoch FROM ideas_until) * 1000)::bigint",
    )
    .bind(bot)
    .bind(ideas)
    .bind(minutes)
    .fetch_one(&env.pool)
    .await
    .expect("publish suggestions")
}

async fn listed(env: &Env) -> Value {
    let bearer = format!("Authorization: Bearer {}", env.key);
    let response = request(env.addr(), "GET", DREAMS, &[&bearer]).await;
    assert_eq!(response.status, 200, "{response:?}");
    serde_json::from_str::<Value>(&response.body).expect("ideas")["bots"].take()
}

fn created(response: &RawResponse) -> i64 {
    assert_eq!(response.status, 200, "{response:?}");
    let body: Value = serde_json::from_str(&response.body).expect("confirmation");
    let id = body["id"].as_i64().expect("created ID");
    assert_eq!(body, json!({"ok":true,"id":id}));
    id
}

#[tokio::test]
async fn snoozing_one_idea_never_extends_the_batch_and_dismissal_survives_republication() {
    let env = Env::start("codex").await;
    let expires = publish(&env, env.bot, &[IDEA, OTHER], 240).await;
    let mut action = json!({"op":"later", "bot_id":env.bot, "idea":IDEA, "expires_at_ms":expires});
    env.post(DREAMS, &action)
        .await
        .assert_json(200, r#"{"ok":true}"#);
    let visible = listed(&env).await;
    assert_eq!(visible[0]["ideas"], json!([OTHER]));
    let current = visible[0]["expires_at_ms"].as_i64().expect("expiry");
    assert!(current < expires);
    action["op"] = json!("dismiss");
    action["expires_at_ms"] = json!(current);
    assert_eq!(env.post(DREAMS, &action).await.status, 409, "still hidden");
    let elapsed = sqlx::query(
        "UPDATE croffle.dream_idea_choices SET hidden_until = now() - interval '1 minute' \
         WHERE bot_id = $1 AND hidden_until BETWEEN now() + interval '59 minutes' \
                                              AND now() + interval '1 hour'",
    )
    .bind(env.bot)
    .execute(&env.pool)
    .await
    .expect("advance beyond snooze");
    assert_eq!(elapsed.rows_affected(), 1);
    assert_eq!(listed(&env).await[0]["ideas"], json!([IDEA, OTHER]));
    action["expires_at_ms"] = json!(expires);
    assert_eq!(
        env.post(DREAMS, &action).await.status,
        409,
        "pre-snooze token"
    );
    action["expires_at_ms"] = json!(current);
    env.post(DREAMS, &action)
        .await
        .assert_json(200, r#"{"ok":true}"#);
    let variant = "  PREPARE  release notes?  ";
    let (other_bot, _) = env.bot("Other", "codex").await;
    publish(&env, other_bot, &[variant], 120).await;
    let late = publish(&env, env.bot, &[variant, OTHER], 65).await;
    let visible = listed(&env).await;
    assert_eq!(visible[0]["ideas"], json!([OTHER]));
    assert_eq!(visible[1]["ideas"], json!([variant]));
    action["expires_at_ms"] = json!(late);
    action["idea"] = json!(variant);
    assert_eq!(env.post(DREAMS, &action).await.status, 409, "dismissed");
    action["op"] = json!("later");
    action["idea"] = json!(OTHER);
    assert_eq!(
        env.post(DREAMS, &action).await.status,
        409,
        "too late to snooze"
    );
    assert_eq!(listed(&env).await, visible);
    assert_eq!(env.count("croffle.schedules").await, 0);
    env.finish().await;
}

#[tokio::test]
async fn only_a_device_can_save_an_exact_current_idea_as_a_disabled_draft() {
    let env = Env::start("codex").await;
    let expired = publish(&env, env.bot, &[IDEA], -1).await;
    let mut action = json!({"op":"skill", "bot_id":env.bot, "idea":IDEA, "expires_at_ms":expired,
        "title":"Release checklist", "summary":"Before a release", "content":"Check the notes.\n".repeat(100)});
    assert_eq!(env.post(DREAMS, &action).await.status, 409);
    let expires = publish(&env, env.bot, &[IDEA, OTHER], 1440).await;
    assert_eq!(
        env.post(DREAMS, &action).await.status,
        409,
        "previous batch"
    );
    action["expires_at_ms"] = json!(expires);
    let auth = Auth::new(env.pool.clone());
    let token = auth.issue(Kind::Node).await.expect("node token");
    let node = auth
        .redeem(&token, Kind::Node, IpAddr::V4(Ipv4Addr::LOCALHOST))
        .await
        .expect("node");
    let bearer = format!("Authorization: Bearer {}", node.key);
    let body = action.to_string();
    request_with_body(env.addr(), "POST", DREAMS, &[JSON], &body)
        .await
        .assert_json(401, r#"{"error":"unauthorized"}"#);
    request_with_body(env.addr(), "POST", DREAMS, &[JSON, &bearer], &body)
        .await
        .assert_json(403, r#"{"error":"forbidden"}"#);
    for (key, value, status) in [
        ("idea", json!("PREPARE release notes?"), 409),
        ("enabled", json!(true), 400),
        ("summary", json!(" "), 400),
        ("title", json!("two\nlines"), 400),
        ("content", json!(format!("Bearer {TOKEN_A}")), 400),
        ("content", json!("x".repeat(8193)), 400),
    ] {
        let mut invalid = action.clone();
        invalid[key] = value;
        assert_eq!(env.post(DREAMS, &invalid).await.status, status, "{key}");
    }
    let before = env.latest().await;
    let id = created(&env.post(DREAMS, &action).await);
    assert_eq!(env.post(DREAMS, &action).await.status, 409);
    let events = env.after(before).await;
    assert_eq!(changed(&events, env.bot), [id.to_string()]);
    assert_eq!(events[0].actor_id, env.device);
    let doc = env.api(env.bot, json!({"op":"read", "id":id})).await;
    assert_eq!(doc["metadata"], json!({"kind":"skill"}));
    for field in ["title", "summary", "content"] {
        assert_eq!(doc[field], action[field]);
    }
    assert_eq!(env.count("croffle.skill_activations").await, 0);
    assert_eq!(env.count("croffle.approvals").await, 0);
    assert_eq!(listed(&env).await[0]["ideas"], json!([OTHER]));
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_confirmed_prompt_can_open_a_chat_for_each_run() {
    let env = Env::start_in("codex", ApprovalMode::Manual).await;
    let expires = publish(&env, env.bot, &[IDEA], 1440).await;
    let action = json!({"op":"schedule", "bot_id":env.bot, "idea":IDEA, "expires_at_ms":expires,
        "text":"Check the changelog.", "cron":"0 9 * * *", "zone":"Asia/Seoul", "new_chat":true});
    let id = created(&env.post(DREAMS, &action).await);
    let approval: String = sqlx::query_scalar(
        "UPDATE croffle.schedules s SET due_at = now() - interval '1 minute' \
         FROM croffle.approvals a \
         WHERE s.id = $1 AND s.new_chat AND s.session_id = $2 AND a.id = s.approval_id \
         RETURNING a.action",
    )
    .bind(id)
    .bind(env.session)
    .fetch_one(&env.pool)
    .await
    .expect("confirmed schedule");
    assert!(approval.contains("in a new chat opened for each run, with the same bots"));
    env.fakes.plan("codex", TOKEN_A, "reply");
    let before = env.latest().await;
    assert_eq!(schedule::pass(&env.chat, &Channels::default()).await, Ok(1));
    let events = env.after(before).await;
    let run = events
        .iter()
        .find(|event| event.kind == "scheduled")
        .expect("delivered")
        .session_id;
    assert_ne!(run, env.session);
    assert!(in_session(events, env.session).is_empty());
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn confirmation_registers_and_delivers_only_the_edited_prompt_once() {
    let env = Env::start_in("codex", ApprovalMode::Manual).await;
    let expires = publish(&env, env.bot, &[IDEA, "prepare release notes?"], 1440).await;
    let text = "Check the public changelog for missing dates.";
    let action = json!({"op":"schedule", "bot_id":env.bot, "idea":IDEA, "expires_at_ms":expires,
        "text":text, "cron":"0 9 * * *", "zone":"Asia/Seoul"});
    for (key, value) in [
        ("text", json!(format!("Bearer {TOKEN_A}"))),
        ("text", json!(" ")),
        ("cron", json!("@daily")),
        ("zone", json!("Nowhere/Here")),
        ("new_chat", json!("yes")),
        ("session_id", json!(env.session)),
    ] {
        let mut invalid = action.clone();
        invalid[key] = value;
        env.post(DREAMS, &invalid)
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
    }
    assert_eq!(env.count("croffle.approvals").await, 0);
    let (a, b) = tokio::join!(env.post(DREAMS, &action), env.post(DREAMS, &action));
    let (accepted, replay) = if a.status == 200 { (a, b) } else { (b, a) };
    let id = created(&accepted);
    replay.assert_json(409, r#"{"error":"conflict"}"#);
    assert_eq!(listed(&env).await, json!([]));
    let approval: String = sqlx::query_scalar(
        "SELECT a.action FROM croffle.schedules s JOIN croffle.approvals a ON s.approval_id = a.id \
         WHERE s.id = $1 AND s.session_id = $2 AND a.session_id = $2 AND a.ai_turn IS NULL \
           AND s.device_id = $3 AND a.requested_by = $3 AND a.decided_by = $3 AND a.state = 'approved' \
           AND s.kind = 'prompt' AND s.body = $4 AND s.recurrence = 'cron' AND s.cron = '0 9 * * *' \
           AND s.zone = 'Asia/Seoul' AND (s.due_at AT TIME ZONE s.zone)::time = '09:00' \
           AND s.due_at > a.decided_at AND s.due_at <= a.decided_at + interval '24 hours'",
    )
    .bind(id)
    .bind(env.session)
    .bind(env.device)
    .bind(text)
    .fetch_one(&env.pool)
    .await
    .expect("confirmed schedule");
    assert!(approval.contains("zone: Asia/Seoul\nrepeat: cron 0 9 * * *"));
    assert!(approval.ends_with(text));
    assert!(!approval.contains(IDEA));
    assert!(!approval.contains("new chat"));
    sqlx::query("UPDATE croffle.schedules SET due_at = now() - interval '1 minute' WHERE id = $1")
        .bind(id)
        .execute(&env.pool)
        .await
        .expect("make due");
    env.fakes.plan("codex", TOKEN_A, "reply");
    let before = env.latest().await;
    assert_eq!(schedule::pass(&env.chat, &Channels::default()).await, Ok(1));
    let events = in_session(env.after(before).await, env.session);
    assert_eq!(events[0].kind, "scheduled");
    assert_eq!(events[0].actor_id, env.device);
    assert_eq!(events[0].text, text);
    let prompt = env.prompt("codex");
    assert!(prompt.contains(schedule::PROMPT_PREFIX), "{prompt}");
    assert!(prompt.ends_with(&format!("\n\n{text}")), "{prompt}");
    assert_eq!(env.count("croffle.schedules").await, 1, "recurs");

    // Device confirmation does not bypass the chat's shared schedule cap.
    sqlx::query(
        "WITH approvals AS (INSERT INTO croffle.approvals \
             (session_id, requested_by, action, state, decided_by, decided_at) \
             SELECT $1, $2, 'Existing routine', 'approved', $2, now() \
             FROM generate_series(1, 63) RETURNING id) \
         INSERT INTO croffle.schedules \
             (session_id, device_id, approval_id, kind, body, due_at, zone, recurrence) \
         SELECT $1, $2, id, 'prompt', 'Existing routine', now() + interval '1 day', 'UTC', 'once' \
         FROM approvals",
    )
    .bind(env.session)
    .bind(env.device)
    .execute(&env.pool)
    .await
    .expect("fill remaining slots");
    let mut next = action;
    next["expires_at_ms"] = json!(publish(&env, env.bot, &[IDEA], 120).await);
    env.post(DREAMS, &next)
        .await
        .assert_json(429, r#"{"error":"limited"}"#);
    assert_eq!(listed(&env).await[0]["ideas"], json!([IDEA]));
    assert_eq!(env.count("croffle.approvals").await, 64);
    Auth::new(env.pool.clone())
        .revoke(env.device)
        .await
        .expect("revoke");
    assert_eq!(env.count("croffle.schedules").await, 0);
    env.finish().await;
}
