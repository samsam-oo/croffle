//! Device keys, not local device, bot, session or cursor numbers, select a
//! workspace on both transports. Rebuild the router to exercise cold lookup.

use croffle_proto::v1::{self, envelope::Payload};
use serde_json::json;
use tokio_tungstenite::tungstenite::http::header::{AUTHORIZATION, SEC_WEBSOCKET_PROTOCOL};

use super::{Client, POLICY, PROTOCOL, authenticate, handshake, is_kind, send_chat, unanswered};
use crate::support::accounts::{ACCOUNTS, Device, finish, serve, start};

#[tokio::test]
async fn overlapping_ids_do_not_mix_private_messages_or_device_revocation() {
    let (mut harness, home) = start().await;
    let mut alice = Device::owner(&harness).await;
    crate::support::accounts::repeat_ids(&harness.db, &[("devices", alice.number)]).await;
    let mut bob = alice.invite("bob").await;
    assert_eq!(alice.number, bob.number);
    let a_bot = alice.bot("Private sketches").await;
    crate::support::accounts::repeat_ids(
        &harness.db,
        &[
            (
                "bot_records",
                alice.get("/api/bots").await[0]["id"]
                    .as_i64()
                    .expect("bot ID"),
            ),
            (
                "session_records",
                a_bot["session_id"].as_i64().expect("session ID"),
            ),
        ],
    )
    .await;
    let b_bot = bob.bot("Secret recipes").await;
    let session = a_bot["session_id"].as_i64().expect("chat ID");
    assert_eq!(b_bot["session_id"], session);
    let addr = harness.addr();
    let (mut a, _, _) = Client::connect(addr, &alice.key, 0).await;
    // A proxy's HTTP Authorization header must not override the auth frame.
    let bearer = format!("Bearer {}", alice.key);
    let headers = [
        (SEC_WEBSOCKET_PROTOCOL, PROTOCOL),
        (AUTHORIZATION, bearer.as_str()),
    ];
    let connection = handshake(addr, "/rpc", &headers).await.expect("upgrade");
    let (mut b, _, _) = Client::from_ws(connection).authenticated(&bob.key, 0).await;
    let sketch = "Draw a golden retriever";
    let recipe = "Bake an apple tart";
    a.send(send_chat(session, sketch)).await;
    b.send(send_chat(session, recipe)).await;
    for (client, text, actor) in [(&mut a, sketch, alice.number), (&mut b, recipe, bob.number)] {
        let live = client
            .until(|frame| {
                assert!(
                    matches!(frame, Payload::Event(_)),
                    "sending {text:?}: {frame:?}"
                );
                is_kind("ai_failed")(frame)
            })
            .await;
        unanswered(&live, session, actor, text);
    }
    a.close().await;
    b.close().await;

    harness.server.stop().await;
    harness.server = serve(&harness.pool, &home).await;
    alice.addr = harness.addr();
    bob.addr = harness.addr();
    let query = json!({"session_id":session, "after":0});
    for (device, text, other) in [
        (&alice, sketch, "Secret recipes"),
        (&bob, recipe, "Private sketches"),
    ] {
        let bots = device.get("/api/bots").await;
        assert!(!bots.to_string().contains(other));
        let history = device.post("/api/chat/history", &query).await;
        let messages: Vec<_> = history["events"]
            .as_array()
            .expect("history")
            .iter()
            .filter(|event| event["kind"] == "user")
            .map(|event| event["text"].as_str().expect("message text"))
            .collect();
        assert_eq!(messages, [text]);
        let (socket, replay, _) = Client::connect(device.addr, &device.key, 0).await;
        let messages: Vec<_> = replay
            .iter()
            .filter(|event| event.kind == "user")
            .map(|event| event.text.as_str())
            .collect();
        assert_eq!(messages, [text]);
        assert!(!replay.iter().any(|event| event.text.contains(other)));
        socket.close().await;
    }

    let link = bob.post(ACCOUNTS, &json!({"op":"pair"})).await;
    let second = bob.join(&link).await;
    assert_eq!(second.user, bob.user);
    let (mut kept, _, _) = Client::connect(alice.addr, &alice.key, 0).await;
    let (revoked, _, _) = Client::connect(bob.addr, &bob.key, 0).await;
    let path = format!("/api/devices/{}/revoke", bob.number);
    second.post(&path, &json!({})).await;
    revoked.refused("unauthorized", POLICY).await;
    assert_eq!(bob.read(ACCOUNTS).await.status, 401);
    assert_eq!(alice.get(ACCOUNTS).await["me"]["id"], alice.user);
    let ping = Payload::Ping(v1::Ping { nonce: 1 });
    kept.send(ping.clone()).await;
    assert_eq!(kept.next().await, ping, "Alice after Bob's revocation");
    kept.close().await;
    finish(harness).await;
}

#[tokio::test]
async fn suspension_disconnects_live_devices_and_denies_replay_until_restored() {
    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let bob = owner.invite("bob").await;
    bob.bot("Private notes").await;
    let (live, history, _) = Client::connect(bob.addr, &bob.key, 0).await;
    assert!(history.iter().any(|event| event.text == "Private notes"));
    let change = |suspended| json!({"op":"suspend", "user":bob.user, "suspended":suspended});
    owner.post(ACCOUNTS, &change(true)).await;
    live.refused("forbidden", POLICY).await;
    assert_eq!(bob.read("/api/bots").await.status, 403);
    let mut denied = Client::open(bob.addr).await;
    denied.send(authenticate(&bob.key, 0)).await;
    denied.refused("forbidden", POLICY).await;
    // Knowing the workspace route is not a valid device credential.
    let mut wrong = bob.key.clone();
    let last = wrong.pop().expect("device key");
    wrong.push(if last == '0' { '1' } else { '0' });
    let mut unknown = Client::open(bob.addr).await;
    unknown.send(authenticate(&wrong, 0)).await;
    unknown.refused("unauthorized", POLICY).await;
    owner.post(ACCOUNTS, &change(false)).await;
    assert_eq!(bob.get(ACCOUNTS).await["me"]["id"], bob.user);
    let (restored, replay, ready) = Client::connect(bob.addr, &bob.key, 0).await;
    assert_eq!(replay, history);
    assert_eq!(ready.device_id, bob.number);
    restored.close().await;
    finish(harness).await;
}
