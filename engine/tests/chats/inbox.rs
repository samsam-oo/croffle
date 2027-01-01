//! The account-wide Inbox over authenticated RPC. A read acknowledges an
//! occurrence, not a chat, a device's position, or a pending decision.

mod chats;
mod social;

use croffle_engine::auth::Kind;
use croffle_engine::events::Events;
use croffle_proto::v1;
use serde_json::{Value, json};

use crate::support::accounts::{ACCOUNTS, Device, finish, start};
use crate::support::mcp::pair;
use crate::support::{self, Harness, RawResponse};

const INBOX: &str = "/api/inbox";

async fn create_chat(device: &Device, name: &str) -> (i64, i64) {
    let session = support::create_bot(device.addr, &device.key, name).await;
    let bot = device
        .get("/api/bots")
        .await
        .as_array()
        .expect("roster")
        .iter()
        .find(|member| member["session_id"] == session)
        .expect("new member")["id"]
        .as_i64()
        .expect("bot ID");
    (session, bot)
}

async fn event(
    harness: &Harness,
    device: &Device,
    session: i64,
    bot: i64,
    kind: &str,
    text: &str,
) -> i64 {
    Events::new(harness.pool.clone())
        .append(
            device.number,
            v1::Event {
                kind: kind.to_owned(),
                text: text.to_owned(),
                bot_id: bot,
                session_id: session,
                ..Default::default()
            },
        )
        .await
        .expect("store event")
        .cursor
}

async fn turn(
    harness: &Harness,
    device: &Device,
    (session, bot): (i64, i64),
    kind: &str,
    text: &str,
) -> i64 {
    event(harness, device, session, bot, "user", "Question").await;
    event(harness, device, session, bot, "ai_started", "").await;
    event(harness, device, session, bot, kind, text).await
}

async fn poll(device: &Device, tag: &str) -> RawResponse {
    let bearer = format!("Authorization: Bearer {}", device.key);
    let condition = format!("If-None-Match: {tag}");
    support::request(device.addr, "GET", INBOX, &[&bearer, &condition]).await
}

async fn write(harness: &Harness, key: &str, body: &Value) -> RawResponse {
    let bearer = format!("Authorization: Bearer {key}");
    support::request_with_body(
        harness.addr(),
        "POST",
        INBOX,
        &["Content-Type: application/json", &bearer],
        &body.to_string(),
    )
    .await
}

fn only(response: &RawResponse) -> Value {
    assert_eq!(response.status, 200);
    let mut feed: Value = serde_json::from_str(&response.body).expect("Inbox");
    let items = feed["items"].as_array_mut().expect("items");
    assert_eq!(items.len(), 1);
    items.pop().expect("one item")
}

#[tokio::test]
async fn a_conditional_read_and_an_update_both_require_an_active_device() {
    let harness = Harness::start().await;
    let owner = Device::owner(&harness).await;
    let (_, node) = pair(&harness, Kind::Node).await;
    let response = owner.read(INBOX).await;
    let condition = format!("If-None-Match: {}", response.header("etag").expect("etag"));
    for key in [None, Some(&node)] {
        let mut headers = vec!["Content-Type: application/json", &condition];
        let bearer = key.map(|key| format!("Authorization: Bearer {key}"));
        if let Some(value) = &bearer {
            headers.push(value);
        }
        let status = if key.is_some() { 403 } else { 401 };
        let read = support::request(owner.addr, "GET", INBOX, &headers).await;
        assert_eq!(read.status, status);
        assert!(read.header("etag").is_none());
        let post = support::request_with_body(
            owner.addr,
            "POST",
            INBOX,
            &headers,
            r#"{"read":["reply:1"]}"#,
        )
        .await;
        assert_eq!(post.status, status);
    }
    let revoked = owner
        .write(&format!("/api/devices/{}/revoke", owner.number), &json!({}))
        .await;
    assert_eq!(revoked.status, 200);
    assert!(revoked.body.is_empty());
    assert_eq!(owner.read(INBOX).await.status, 401);
    harness.finish().await;
}

#[tokio::test]
async fn security_notifications_are_default_off_workspace_scoped_and_active_device_only() {
    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let member = owner.invite("member").await;
    let second = owner
        .join(&owner.post(ACCOUNTS, &json!({"op":"pair"})).await)
        .await;
    let path = "/api/notifications/security";
    owner
        .read(path)
        .await
        .assert_json(200, r#"{"enabled":false}"#);
    let (_, node) = pair(&harness, Kind::Node).await;
    for (key, status) in [(None, 401), (Some(node.as_str()), 403)] {
        let bearer = key.map(|key| format!("Authorization: Bearer {key}"));
        let mut headers = vec!["Content-Type: application/json"];
        if let Some(bearer) = &bearer {
            headers.push(bearer);
        }
        assert_eq!(
            support::request(owner.addr, "GET", path, &headers)
                .await
                .status,
            status
        );
        assert_eq!(
            support::request_with_body(owner.addr, "POST", path, &headers, r#"{"enabled":true}"#)
                .await
                .status,
            status
        );
    }
    let bearer = format!("Authorization: Bearer {}", owner.key);
    for body in [
        r#"{}"#,
        r#"{"enabled":null}"#,
        r#"{"enabled":"true"}"#,
        r#"{"enabled":1}"#,
        r#"{"enabled":true,"other":false}"#,
        r#"[true]"#,
    ] {
        assert_eq!(
            support::request_with_body(
                owner.addr,
                "POST",
                path,
                &["Content-Type: application/json", &bearer],
                body,
            )
            .await
            .status,
            400,
            "{body}"
        );
    }
    owner.post(path, &json!({"enabled":true})).await;
    second
        .read(path)
        .await
        .assert_json(200, r#"{"enabled":true}"#);
    member
        .read(path)
        .await
        .assert_json(200, r#"{"enabled":false}"#);
    owner
        .post(
            &format!("/api/devices/{}/revoke", second.number),
            &json!({}),
        )
        .await;
    assert_eq!(second.read(path).await.status, 401);
    assert_eq!(
        support::request_with_body(
            second.addr,
            "POST",
            path,
            &[
                "Content-Type: application/json",
                &format!("Authorization: Bearer {}", second.key)
            ],
            r#"{"enabled":false}"#,
        )
        .await
        .status,
        401
    );
    owner
        .read(path)
        .await
        .assert_json(200, r#"{"enabled":true}"#);
    finish(harness).await;
}

#[tokio::test]
async fn vault_dispatches_are_private_to_the_workspace_and_age_out_without_chat_events() {
    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let member = owner.invite("member").await;
    let (_, bot) = create_chat(&owner, "Private bot").await;
    owner
        .post("/api/notifications/security", &json!({"enabled":true}))
        .await;
    let initial = owner.read(INBOX).await;
    let tag = initial.header("etag").expect("etag");
    let site = "https://private.example.com";
    sqlx::query(
        "INSERT INTO croffle.vault_activity (bot, origin, outcome) \
         VALUES ($1, $2, 'failed'), ($1, $2, 'denied'), ($1, $2, 'cancelled')",
    )
    .bind(bot)
    .bind(site)
    .execute(&harness.pool)
    .await
    .expect("attempts that never reached a browser");
    assert_eq!(poll(&owner, tag).await.status, 304);

    let (position, at): (i64, i64) = sqlx::query_as(
        "INSERT INTO croffle.vault_activity (bot, origin, outcome, automatic, dispatched_at_ms, notice_at) \
         VALUES ($1, $2, 'dispatched', true, floor(extract(epoch FROM now()) * 1000)::bigint, clock_timestamp()) \
         RETURNING position, dispatched_at_ms",
    )
    .bind(bot)
    .bind(site)
    .fetch_one(&harness.pool)
    .await
    .expect("automatic dispatch");
    let response = poll(&owner, tag).await;
    let dispatch = only(&response);
    assert_eq!(
        dispatch,
        json!({
            "id":format!("vault:{position}"), "kind":"vault", "at":at, "count":1,
            "title":"A bot used a secure form automatically",
            "body":"Sent to the browser. Review Vault activity for details.",
            "pending":false, "read":false, "cursor":null, "session":null, "room":null, "target":null,
            "sender":null, "chat":null, "unread":1, "action":null
        })
    );
    member.read(INBOX).await.assert_json(200, r#"{"items":[]}"#);
    let preview = json!({"item":dispatch["id"]});
    for device in [&owner, &member] {
        let denied = support::request_with_body(
            device.addr,
            "POST",
            "/api/notifications/preview",
            &[
                "Content-Type: application/json",
                &format!("Authorization: Bearer {}", device.key),
            ],
            &preview.to_string(),
        )
        .await;
        assert_eq!(denied.status, 400);
    }
    owner.post(INBOX, &json!({"read":[dispatch["id"]]})).await;
    let read = owner.read(INBOX).await;
    assert_eq!(only(&read)["read"], true);
    assert_eq!(only(&read)["unread"], 0);
    let tag = read.header("etag").expect("etag");
    sqlx::query(
        "UPDATE croffle.vault_activity SET dispatched_at_ms = dispatched_at_ms - 604800001, \
             notice_at = notice_at - interval '168 hours 1 millisecond' \
         WHERE position = $1",
    )
    .bind(position)
    .execute(&harness.pool)
    .await
    .expect("dispatch outside the seven-day window");
    poll(&owner, tag).await.assert_json(200, r#"{"items":[]}"#);
    finish(harness).await;
}

#[tokio::test]
async fn accounts_that_read_at_once_each_get_their_own_feed() {
    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let member = owner.invite("member").await;
    let chat = create_chat(&owner, "Scout").await;
    turn(&harness, &owner, chat, "assistant", "For the owner").await;
    let (first, again, other) =
        tokio::join!(owner.read(INBOX), owner.read(INBOX), member.read(INBOX));
    assert_eq!(only(&first)["body"], "For the owner");
    assert_eq!(only(&again)["body"], "For the owner");
    other.assert_json(200, r#"{"items":[]}"#);
    finish(harness).await;
}

#[tokio::test]
async fn a_late_device_cannot_read_a_newer_reply_or_another_accounts_inbox() {
    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let second = owner
        .join(&owner.post(ACCOUNTS, &json!({"op":"pair"})).await)
        .await;
    let member = owner.invite("member").await;
    let chat = create_chat(&owner, "Scout").await;
    crate::support::accounts::repeat_ids(&harness.db, &[("session_records", chat.0)]).await;
    assert_eq!(create_chat(&member, "Planner").await.0, chat.0);
    turn(&harness, &owner, chat, "assistant", "First").await;
    let before = owner.read(INBOX).await;
    let first = only(&before);
    let tag = before.header("etag").expect("etag");
    let unchanged = poll(&second, tag).await;
    assert_eq!(unchanged.status, 304);
    assert_eq!(unchanged.header("etag"), Some(tag));
    assert!(unchanged.body.is_empty());
    assert_eq!(first["kind"], "reply");
    assert_eq!(first["session"], chat.0.to_string());
    assert_eq!(first["read"], false);
    assert_eq!(first["unread"], 1);
    assert_eq!(first["pending"], false);
    assert_eq!(first["title"], "General · Scout");
    assert_eq!(first["chat"], "General");
    assert_eq!(
        first["sender"],
        json!({"kind":"bot", "id":chat.1.to_string(), "name":"Scout"})
    );
    let cursor = turn(&harness, &owner, chat, "assistant", "Second").await;
    let next = poll(&second, tag).await;
    let latest = only(&next);
    let next_tag = next.header("etag").expect("new etag");
    assert_ne!(tag, next_tag);
    assert_ne!(first["id"], latest["id"]);
    assert_eq!(latest["count"], 2);
    assert_eq!(latest["unread"], 2);
    assert_eq!(latest["cursor"], cursor.to_string());
    assert!(latest["body"].as_str().expect("preview").contains("Second"));
    poll(&member, next_tag)
        .await
        .assert_json(200, r#"{"items":[]}"#);
    let read = json!({"read":[latest["id"]]});
    member.post(INBOX, &read).await;
    owner.post(INBOX, &json!({"read":[first["id"]]})).await;
    let late = only(&second.read(INBOX).await);
    assert_eq!(late["read"], false);
    assert_eq!(late["unread"], 2);
    assert_eq!(second.post(INBOX, &read).await, json!({"ok":true}));
    let seen = only(&poll(&owner, next_tag).await);
    assert_eq!(seen["read"], true);
    assert_eq!(seen["unread"], 0);
    // Reading the second one covers the first, which was never read itself.
    for (text, count, unread) in [("Third", 3, 1), ("Fourth", 4, 2)] {
        turn(&harness, &owner, chat, "assistant", text).await;
        let item = only(&second.read(INBOX).await);
        assert_eq!(item["read"], false);
        assert_eq!(item["count"], count);
        assert_eq!(item["unread"], unread);
    }
    finish(harness).await;
}

#[tokio::test]
async fn marking_a_failure_read_never_resolves_it_and_a_repeat_read_cannot_reopen_it() {
    let harness = Harness::start().await;
    let device = Device::owner(&harness).await;
    let chat = create_chat(&device, "Scout").await;
    turn(&harness, &device, chat, "ai_failed", "unavailable").await;
    let failure = only(&device.read(INBOX).await);
    assert_eq!(failure["kind"], "failure");
    let read = json!({"read":[failure["id"]]});
    device.post(INBOX, &read).await;
    let seen = device.read(INBOX).await;
    let tag = seen.header("etag").expect("etag");
    let pending = only(&seen);
    assert_eq!(pending["read"], true);
    assert_eq!(pending["pending"], true);
    device.post(INBOX, &json!({"resolve":failure["id"]})).await;
    device.post(INBOX, &read).await;
    let handled = only(&poll(&device, tag).await);
    assert_eq!(handled["id"], pending["id"]);
    assert_eq!(handled["read"], true);
    assert_eq!(handled["pending"], false);

    // Another language is another feed, of the same occurrences.
    let english = device.read(INBOX).await;
    device
        .post("/api/inbox/alerts", &json!({"language":"ko"}))
        .await;
    let translated = poll(&device, english.header("etag").expect("etag")).await;
    let mut korean = only(&translated);
    assert_eq!(
        korean["body"],
        "답장을 끝내지 못했어요. 채팅을 열어 작업을 확인해 주세요."
    );
    korean["body"] = handled["body"].clone();
    assert_eq!(korean, handled);
    let tag = translated.header("etag").expect("etag");
    assert_eq!(poll(&device, tag).await.status, 304);
    harness.finish().await;
}

#[tokio::test]
async fn cleanup_keeps_a_read_old_failure_until_handled_and_never_resurrects_it() {
    let harness = Harness::start().await;
    let device = Device::owner(&harness).await;
    let (session, bot) = create_chat(&device, "Scout").await;
    sqlx::query(
        "INSERT INTO croffle.events \
             (actor_id, session_id, bot_id, kind, text, approval_id, created_at_ms) \
         SELECT $1, $2, $3, kind, body, 0, \
             floor(extract(epoch FROM now() - interval '10 days') * 1000)::bigint \
         FROM (VALUES (1, 'user', 'Question'), (2, 'ai_started', ''), \
                      (3, 'ai_failed', 'unavailable')) AS old(n, kind, body) ORDER BY n",
    )
    .bind(device.number)
    .bind(session)
    .bind(bot)
    .execute(&harness.pool)
    .await
    .expect("store an old turn");
    let failure = only(&device.read(INBOX).await);
    assert_eq!(failure["pending"], true);
    let read = json!({"read":[failure["id"]]});
    device.post(INBOX, &read).await;
    sqlx::query("UPDATE croffle.inbox_reads SET read_at = now() - interval '9 days'")
        .execute(&harness.pool)
        .await
        .expect("age the read too");
    device.post(INBOX, &read).await;
    assert_eq!(only(&device.read(INBOX).await)["read"], true);
    device.post(INBOX, &json!({"resolve":failure["id"]})).await;
    device.post(INBOX, &read).await;
    assert_eq!(device.get(INBOX).await, json!({"items":[]}));
    harness.finish().await;
}

#[tokio::test]
async fn only_ids_of_visible_occurrences_can_be_recorded_in_bounded_batches() {
    let harness = Harness::start().await;
    let device = Device::owner(&harness).await;
    let chat = create_chat(&device, "Scout").await;
    turn(&harness, &device, chat, "assistant", "Ready").await;
    let item = only(&device.read(INBOX).await);
    for body in [
        json!({"read":[item["id"]], "resolve":"failure:1"}),
        json!({"resolve":item["id"]}),
        json!({"read":[item["id"], ""]}),
        json!({"read":["a".repeat(129)]}),
        json!({"read":vec![&item["id"];101]}),
    ] {
        assert_eq!(write(&harness, &device.key, &body).await.status, 400);
    }
    assert_eq!(only(&device.read(INBOX).await)["read"], false);
    let mut batch = vec![json!("a".repeat(128)); 99];
    batch.push(item["id"].clone());
    device.post(INBOX, &json!({"read":batch})).await;
    assert_eq!(only(&device.read(INBOX).await)["read"], true);
    let stored: Vec<String> = sqlx::query_scalar("SELECT id FROM croffle.inbox_reads")
        .fetch_all(&harness.pool)
        .await
        .expect("only actual occurrences");
    assert_eq!(json!(stored), json!([item["id"]]));
    harness.finish().await;
}
