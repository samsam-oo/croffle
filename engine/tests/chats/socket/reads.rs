//! What one device has read clears on the account's other devices: marks of
//! typed RPC `MarkRead` calls and the `chat_read` events they stream.

use croffle_engine::auth::Kind;
use croffle_engine::db::PgPool;
use croffle_engine::events::Events;
use croffle_proto::v1;
use croffle_proto::v1::rpc_frame::Payload as RpcPayload;
use futures_util::future::join_all;
use serde_json::{Value, json};

use super::{Client, events, is_kind, last_event};
use crate::support::accounts::{Device, finish, start};
use crate::support::mcp;
use crate::support::{self, Harness};

/// The largest number a JavaScript client holds exactly.
const MAX: i64 = 9_007_199_254_740_991;

/// Adds a bot and returns its chat and its own ID.
async fn chat(device: &Device, name: &str) -> (i64, i64) {
    let session = device.bot(name).await["session_id"]
        .as_i64()
        .expect("chat ID");
    let roster = device.get("/api/bots").await;
    let bot = roster
        .as_array()
        .expect("roster")
        .iter()
        .find(|bot| bot["session_id"] == session)
        .expect("new bot")["id"]
        .as_i64()
        .expect("bot ID");
    (session, bot)
}

async fn store(pool: &PgPool, device: &Device, chat: (i64, i64), kind: &str) -> i64 {
    let event = v1::Event {
        kind: kind.to_owned(),
        session_id: chat.0,
        bot_id: chat.1,
        text: "Hello".to_owned(),
        ..v1::Event::default()
    };
    let stored = Events::new(pool.clone()).append(device.number, event).await;
    stored.expect("store event").cursor
}

/// Cursor, actor, session, bot and text of every `chat_read` event.
async fn marks(pool: &PgPool) -> Vec<(i64, i64, i64, i64, String)> {
    sqlx::query_as(
        "SELECT cursor, actor_id, session_id, bot_id, text FROM croffle.events \
         WHERE kind = 'chat_read' ORDER BY cursor",
    )
    .fetch_all(pool)
    .await
    .expect("read events")
}

/// Fixture notation only: every request is a typed MarkRead, not JSON on wire.
fn mark(body: &Value) -> RpcPayload {
    let number = |name: &str| {
        body.get(name)
            .map_or(0, |value| value.as_i64().expect("integer fixture"))
    };
    RpcPayload::MarkRead(v1::RpcMarkRead {
        chat: number("chat"),
        cursor: number("cursor"),
        room: body
            .get("room")
            .map_or("", |value| value.as_str().expect("room fixture"))
            .to_owned(),
        count: number("count"),
    })
}

async fn seen(device: &Device, body: Value) {
    let response = support::domain::call(device.addr, &device.key, mark(&body))
        .await
        .expect("read mark accepted");
    assert!(matches!(response, RpcPayload::Ok(_)), "{response:?}");
}

async fn refused(device: &Device, body: Value) {
    let response = support::domain::call(device.addr, &device.key, mark(&body))
        .await
        .expect_err("read mark refused");
    assert_eq!(response.status, 400, "{body}");
}

async fn future(device: &Device, body: Value) {
    let response = support::domain::call(device.addr, &device.key, mark(&body))
        .await
        .expect_err("future position refused");
    assert_eq!(response.status, 409, "{body}");
}

#[tokio::test]
async fn a_chat_read_on_one_device_is_read_once_on_the_others() {
    let harness = Harness::start().await;
    let pool = &harness.pool;
    let phone = Device::owner(&harness).await;
    let mac = Device::owner(&harness).await;
    let atlas = chat(&phone, "Atlas").await;
    let (session, _) = atlas;
    let other = chat(&phone, "Other").await;
    let (mut live, ..) = Client::connect(mac.addr, &mac.key, 0).await;

    // A future cursor cannot cover messages that have not arrived.
    future(&phone, json!({"chat":session, "cursor":MAX})).await;
    assert!(marks(pool).await.is_empty());

    let question = store(pool, &phone, atlas, "user").await;
    let answer = store(pool, &phone, atlas, "assistant").await;
    seen(&phone, json!({"chat":session, "cursor":answer})).await;
    let frames = live.until(is_kind("chat_read")).await;
    let read = last_event(&frames);
    assert_eq!(read.text, format!("chat:{session}:{answer}"));
    assert_eq!(read.actor_id, phone.number);
    assert_eq!((read.session_id, read.bot_id), (0, 0));

    // A repeat, less, another chat's message, and work without a message
    // are nothing new, whichever device reports it.
    store(pool, &phone, other, "assistant").await;
    let working = store(pool, &phone, atlas, "ai_delta").await;
    for cursor in [answer, question, working] {
        seen(&mac, json!({"chat":session, "cursor":cursor})).await;
    }
    assert_eq!(marks(pool).await.len(), 1);

    // More than the log holds must not cover what comes later.
    store(pool, &phone, atlas, "assistant").await;
    let end = store(pool, &phone, atlas, "ai_delta").await;
    future(&mac, json!({"chat":session, "cursor":MAX})).await;
    seen(&mac, json!({"chat":session, "cursor":end})).await;
    let frames = live.until(is_kind("chat_read")).await;
    assert_eq!(last_event(&frames).text, format!("chat:{session}:{end}"));
    let later = store(pool, &phone, atlas, "user").await;
    seen(&mac, json!({"chat":session, "cursor":later})).await;
    let stored = marks(pool).await;
    assert_eq!(stored.len(), 3);
    assert_eq!(stored[2].4, format!("chat:{session}:{later}"));

    // The log now ends in a mark: a fresh client gets none but is past it,
    // while a resumed one gets every mark in its place.
    let (mut fresh, tail, ready) = Client::connect(mac.addr, &mac.key, 0).await;
    assert!(tail.iter().all(|event| event.kind != "chat_read"));
    assert_eq!(tail.last().map(|event| event.cursor), Some(later));
    assert_eq!(ready.cursor, stored[2].0);
    let (resumed, replay, _) = Client::connect(mac.addr, &mac.key, question).await;
    assert!(replay.is_sorted_by_key(|event| event.cursor));
    let replayed: Vec<_> = replay
        .iter()
        .filter(|event| event.kind == "chat_read")
        .map(|event| event.cursor)
        .collect();
    assert_eq!(
        replayed,
        stored.iter().map(|mark| mark.0).collect::<Vec<_>>()
    );

    let last = store(pool, &phone, atlas, "assistant").await;
    seen(&phone, json!({"chat":session, "cursor":last})).await;
    let frames = fresh.until(is_kind("chat_read")).await;
    let kinds: Vec<_> = events(&frames).iter().map(|e| e.kind.as_str()).collect();
    assert_eq!(kinds, ["assistant", "chat_read"]);

    // Reading is no activity of the chat and no part of its history.
    let history = json!({"session_id":session, "after":0});
    let history = phone.post("/api/chat/history", &history).await;
    assert!(!history.to_string().contains("chat_read"));
    for client in [live, fresh, resumed] {
        client.close().await;
    }
    harness.finish().await;
}

#[tokio::test]
async fn marks_of_several_devices_at_once_only_move_forward() {
    let harness = Harness::start().await;
    let phone = Device::owner(&harness).await;
    let mac = Device::owner(&harness).await;
    let atlas = chat(&phone, "Atlas").await;
    let mut cursors = Vec::new();
    for _ in 0..8 {
        cursors.push(store(&harness.pool, &phone, atlas, "assistant").await);
    }
    join_all(cursors.iter().enumerate().map(|(n, cursor)| {
        let device = if n % 2 == 0 { &phone } else { &mac };
        seen(device, json!({"chat":atlas.0, "cursor":cursor}))
    }))
    .await;
    let read: Vec<i64> = marks(&harness.pool)
        .await
        .iter()
        .map(|mark| mark.4.rsplit(':').next().expect("cursor"))
        .map(|cursor| cursor.parse().expect("decimal cursor"))
        .collect();
    assert!(read.is_sorted_by(|a, b| a < b), "{read:?}");
    assert_eq!(read.last(), cursors.last());
    harness.finish().await;
}

#[tokio::test]
async fn only_a_device_marks_a_chat_it_can_see() {
    let harness = Harness::start().await;
    let pool = &harness.pool;
    let device = Device::owner(&harness).await;
    let atlas = chat(&device, "Atlas").await;
    let cursor = store(pool, &device, atlas, "assistant").await;
    let room = "ab".repeat(16);
    for body in [
        json!({}),
        json!({"chat":atlas.0}),
        json!({"chat":atlas.0, "cursor":0}),
        json!({"chat":atlas.0, "cursor":-1}),
        json!({"chat":atlas.0, "cursor":MAX + 1}),
        json!({"chat":0, "cursor":cursor}),
        json!({"chat":atlas.0, "cursor":cursor, "count":1}),
        json!({"chat":atlas.0, "cursor":cursor, "room":room, "count":1}),
        json!({"room":room, "count":0}),
        json!({"room":room, "count":MAX + 1}),
        json!({"room":"\0", "count":1}),
        json!({"room":room, "count":1}),
        json!({"chat":atlas.0 + 1000, "cursor":cursor}),
    ] {
        refused(&device, body).await;
    }

    let hidden: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, title, channel_only) \
         VALUES ($1, false, 'Channel', true) RETURNING id",
    )
    .bind(atlas.1)
    .fetch_one(pool)
    .await
    .expect("channel-only chat");
    let cursor = store(pool, &device, (hidden, atlas.1), "assistant").await;
    refused(&device, json!({"chat":hidden, "cursor":cursor})).await;

    let body = json!({"chat":atlas.0, "cursor":cursor});
    let (_, node) = mcp::pair(&harness, Kind::Node).await;
    let unknown = "0".repeat(64);
    for (key, status) in [
        ("", 400),
        ("not-a-key", 400),
        ("00", 401),
        (unknown.as_str(), 401),
        (node.as_str(), 403),
    ] {
        let response = support::domain::call(device.addr, key, mark(&body))
            .await
            .expect_err("only devices mark reads");
        assert_eq!(response.status, status);
    }
    sqlx::query("UPDATE croffle.session_records SET deleted_at = now() WHERE id = $1")
        .bind(atlas.0)
        .execute(pool)
        .await
        .expect("delete the chat");
    refused(&device, body.clone()).await;
    assert!(marks(pool).await.is_empty());

    let revoked = Device::owner(&harness).await;
    device
        .post(
            &format!("/api/devices/{}/revoke", revoked.number),
            &json!({}),
        )
        .await;
    let response = support::domain::call(device.addr, &revoked.key, mark(&body))
        .await
        .expect_err("revoked device cannot mark a read");
    assert_eq!(response.status, 401);
    assert!(marks(pool).await.is_empty());
    harness.finish().await;
}

/// A room of `me` and a friend with `count` messages, as this workspace
/// stores it.
async fn room(pool: &PgPool, me: &str, id: &str, bot: Option<i64>, count: usize) {
    let friend = "f".repeat(32);
    let messages: Vec<_> = (1..=count)
        .map(|n| {
            json!({"id":format!("{n:032x}"), "author":friend, "kind":"message", "target":null,
                   "reply_to":null, "text":"Hello", "via_bot":false})
        })
        .collect();
    let mut timeline = json!({"id":id, "title":"Trip", "host":me, "status":"active", "members":[
        {"id":me, "name":"Me", "bot":bot.map(|_| "Atlas"), "allow_bots":false},
        {"id":friend, "name":"Sam", "bot":null, "allow_bots":false}
    ], "messages":messages});
    if bot.is_some() {
        timeline["direct"] = json!(true);
    }
    sqlx::query(
        "INSERT INTO croffle.people_rooms (id, me, bot_id, timeline) VALUES ($1, $2, $3, $4)",
    )
    .bind(id)
    .bind(me)
    .bind(bot)
    .bind(timeline)
    .execute(pool)
    .await
    .expect("store room");
}

#[tokio::test]
async fn a_room_is_marked_by_its_messages_and_only_for_its_own_account() {
    let (harness, _home) = start().await;
    let pool = &harness.pool;
    let phone = Device::owner(&harness).await;
    let mac = Device::owner(&harness).await;
    let bob = phone.invite("bob").await;
    let trip = "ab".repeat(16);
    room(pool, &phone.user, &trip, None, 3).await;
    let shown = phone.get("/api/people").await;
    let messages = shown["rooms"][0]["room"]["messages"].as_array();
    assert_eq!(messages.expect("messages").len(), 3);
    let (mut live, ..) = Client::connect(mac.addr, &mac.key, 0).await;

    seen(&phone, json!({"room":trip, "count":2})).await;
    seen(&phone, json!({"room":trip, "count":2})).await;
    seen(&mac, json!({"room":trip, "count":1})).await;
    future(&mac, json!({"room":trip, "count":100})).await;
    seen(&mac, json!({"room":trip, "count":3})).await;
    seen(&phone, json!({"room":trip, "count":3})).await;
    let mut frames = live.until(is_kind("chat_read")).await;
    frames.extend(live.until(is_kind("chat_read")).await);
    let read: Vec<_> = events(&frames)
        .into_iter()
        .filter(|event| event.kind == "chat_read")
        .map(|event| (event.actor_id, event.session_id, event.text.clone()))
        .collect();
    let expected = [
        (phone.number, 0, format!("room:{trip}:2")),
        (mac.number, 0, format!("room:{trip}:3")),
    ];
    assert_eq!(read, expected);
    assert_eq!(marks(pool).await.len(), 2);

    // The copy that only a bot answers from is no room of its owner.
    let atlas = chat(&phone, "Atlas").await;
    let answering = "cd".repeat(16);
    room(pool, &phone.user, &answering, Some(atlas.1), 2).await;
    refused(&phone, json!({"room":answering, "count":1})).await;

    // Another account has its own log. A foreign cursor beyond that log
    // is a conflict, not a clamp; a position in its own log still grants
    // no access to the other account's chat or room.
    let cursor = store(pool, &phone, atlas, "assistant").await;
    refused(&bob, json!({"room":trip, "count":3})).await;
    future(&bob, json!({"chat":atlas.0, "cursor":cursor})).await;
    let bob_chat = chat(&bob, "Bob's chat").await;
    let bob_pool = pool.workspace(&bob.user);
    let bob_cursor = store(&bob_pool, &bob, bob_chat, "assistant").await;
    refused(&bob, json!({"chat":atlas.0, "cursor":bob_cursor})).await;
    assert!(marks(&bob_pool).await.is_empty());
    assert_eq!(marks(pool).await.len(), 2);
    live.close().await;
    finish(harness).await;
}
