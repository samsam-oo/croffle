//! Private reactions through the public RPC transport and shared bot backend.

use base64::Engine as _;
use croffle_engine::events::reactions::PER_ACTOR;
use croffle_engine_records::chat::reactions::react as react_as;

use super::*;

const EMOJI: [&str; 9] = ["👍", "❤️", "😂", "🎉", "🔥", "👀", "✅", "🤔", "🌟"];

async fn add(env: &Env, device: &Device, chat: (i64, i64), kind: &str, text: &str) -> v1::Event {
    env.events
        .append(
            device.number,
            v1::Event {
                kind: kind.to_owned(),
                bot_id: chat.1,
                session_id: chat.0,
                text: text.to_owned(),
                ..Default::default()
            },
        )
        .await
        .expect("stored event")
}

async fn react(
    client: &mut Client,
    id: u32,
    session: i64,
    cursor: i64,
    emoji: &str,
    on: bool,
    status: u32,
) {
    let reply = client
        .invoke(
            id,
            v1::RpcMethod::ChatReact,
            Some(&json!({
                "session_id":session, "cursor":cursor, "emoji":emoji, "on":on,
            })),
        )
        .await;
    assert_eq!(reply.status, status, "{}", value(&reply));
    if status == 200 {
        assert_eq!(value(&reply), json!({"ok":true}));
    }
}

async fn history(client: &mut Client, id: u32, session: i64) -> Vec<serde_json::Value> {
    let reply = client
        .invoke(
            id,
            v1::RpcMethod::ChatHistory,
            Some(&json!({"session_id":session,"after":0})),
        )
        .await;
    assert_eq!(reply.status, 200);
    value(&reply)["events"]
        .as_array()
        .expect("history events")
        .clone()
}

fn message(events: &[serde_json::Value], cursor: i64) -> &serde_json::Value {
    events
        .iter()
        .find(|event| event["cursor"] == cursor)
        .expect("target event")
}

fn actors(event: &serde_json::Value, emoji: &str) -> Vec<String> {
    event["chat_reactions"]["reactions"]
        .as_array()
        .expect("reaction state")
        .iter()
        .find(|reaction| reaction["emoji"] == emoji)
        .map_or_else(Vec::new, |reaction| {
            reaction["by"]
                .as_array()
                .expect("actors")
                .iter()
                .map(|actor| actor.as_str().expect("actor").to_owned())
                .collect()
        })
}

async fn delta(client: &mut Client, id: u32, target: i64, by: &str, on: bool) -> v1::Event {
    let event = client.event(id).await;
    assert_eq!(event.kind, "chat_react");
    let text: serde_json::Value = serde_json::from_str(&event.text).expect("delta JSON");
    assert_eq!(
        (
            text["of"].as_i64(),
            text["by"].as_str(),
            text["on"].as_bool()
        ),
        (Some(target), Some(by), Some(on))
    );
    assert!(event.chat_reactions.is_none());
    event
}

#[tokio::test]
async fn rpc_private_reactions_live_replay_and_snapshots_use_canonical_split_targets() {
    let env = Env::start().await;
    let phone = Device::owner(&env.harness).await;
    let mac = Device::owner(&env.harness).await;
    let chat = env.chat(&phone, "Private reactions").await;
    let user = add(&env, &phone, chat, "user", "Question").await;
    let started = add(&env, &phone, chat, "ai_started", &user.cursor.to_string()).await;
    add(&env, &phone, chat, "ai_delta", "first").await;
    let split = add(&env, &phone, chat, "ai_boundary", "5").await;
    add(&env, &phone, chat, "ai_tool", "/history read").await;
    let streamed = add(&env, &phone, chat, "ai_delta", "second").await;
    let ending = add(&env, &phone, chat, "assistant", "firstsecond").await;
    let mut live = Client::connect(&mac).await;
    live.send(
        1,
        CALL_MS,
        Payload::Subscribe(v1::RpcSubscribe {
            after: ending.cursor,
            recent: false,
            rooms: false,
        }),
    )
    .await;
    assert_eq!(live.subscribed(1).await, (Vec::new(), ending.cursor));
    let mut writer = Client::connect(&phone).await;
    let mut other = Client::connect(&mac).await;

    react(&mut writer, 1, chat.0, user.cursor, "👍", true, 200).await;
    let added = delta(&mut live, 1, user.cursor, "user", true).await;
    assert_eq!(
        (added.actor_id, added.bot_id, added.session_id),
        (phone.number, chat.1, chat.0)
    );
    // Another device is the same account actor, not a second reaction.
    react(&mut other, 1, chat.0, user.cursor, "👍", true, 200).await;
    assert_eq!(env.events.latest().await.expect("latest"), added.cursor);
    react(&mut other, 2, chat.0, user.cursor, "👍", false, 200).await;
    let removed = delta(&mut live, 1, user.cursor, "user", false).await;
    assert_eq!(removed.actor_id, mac.number);

    // A /history ending ID and a streamed cursor name the last split bubble.
    react_as(
        &env.services,
        phone.number,
        chat.0,
        Some(chat.1),
        ending.cursor,
        "👩🏽‍💻",
        true,
    )
    .await
    .expect("bot reaction");
    delta(&mut live, 1, split.cursor, "bot", true).await;
    react(&mut writer, 2, chat.0, streamed.cursor, "👩🏽‍💻", true, 200).await;
    let latest = delta(&mut live, 1, split.cursor, "user", true).await;
    let events = history(&mut writer, 3, chat.0).await;
    let own = message(&events, user.cursor);
    assert_eq!(own["chat_reactions"]["changed"], removed.cursor);
    assert_eq!(own["chat_reactions"]["reactions"], json!([]));
    let state = message(&events, split.cursor);
    assert_eq!(state["chat_reactions"]["changed"], latest.cursor);
    let mut by = actors(state, "👩🏽‍💻");
    by.sort();
    assert_eq!(by, ["bot", "user"]);
    assert!(
        message(&events, started.cursor)
            .get("chat_reactions")
            .is_none()
    );
    assert!(
        message(&events, ending.cursor)
            .get("chat_reactions")
            .is_none()
    );

    for recent in [false, true] {
        let mut reconnected = Client::connect(&phone).await;
        reconnected
            .send(
                1,
                CALL_MS,
                Payload::Subscribe(v1::RpcSubscribe {
                    after: 0,
                    recent,
                    rooms: false,
                }),
            )
            .await;
        let (events, through) = reconnected.subscribed(1).await;
        assert!(through >= latest.cursor);
        let target = events
            .iter()
            .find(|event| event.cursor == split.cursor)
            .expect("split snapshot");
        let state = target.chat_reactions.as_ref().expect("durable reactions");
        assert_eq!(state.changed, latest.cursor);
        assert_eq!(state.reactions[0].emoji, "👩🏽‍💻");
        assert_eq!(state.reactions[0].by.len(), 2);
        reconnected.close().await;
    }
    react_as(
        &env.services,
        mac.number,
        chat.0,
        Some(chat.1),
        split.cursor,
        "👩🏽‍💻",
        false,
    )
    .await
    .expect("bot removes using another alias");
    delta(&mut live, 1, split.cursor, "bot", false).await;
    react(&mut writer, 4, chat.0, ending.cursor, "👩🏽‍💻", false, 200).await;
    let empty = delta(&mut live, 1, split.cursor, "user", false).await;
    let events = history(&mut writer, 5, chat.0).await;
    assert_eq!(
        message(&events, split.cursor)["chat_reactions"],
        json!({"changed":empty.cursor,"reactions":[]})
    );
    let tree = writer.invoke(6, v1::RpcMethod::ChatTreeGet, None).await;
    assert_eq!(tree.status, 200);
    let tree = value(&tree);
    let listed = tree["chats"]
        .as_array()
        .expect("chat list")
        .iter()
        .find(|listed| listed["id"] == chat.0)
        .expect("listed chat");
    assert_eq!(
        listed["activity"], ending.cursor,
        "reactions do not reorder chats"
    );
    live.close().await;
    writer.close().await;
    other.close().await;
    env.finish().await;
}

#[tokio::test]
async fn rpc_private_reactions_alias_limits_and_concurrent_idempotency_cover_both_roles() {
    let env = Env::start().await;
    let phone = Device::owner(&env.harness).await;
    let mac = Device::owner(&env.harness).await;
    let chat = env.chat(&phone, "Reaction budget").await;
    let user = add(&env, &phone, chat, "user", "Question").await;
    let root = add(&env, &phone, chat, "ai_started", &user.cursor.to_string()).await;
    let mut aliases = vec![root.cursor];
    for _ in 0..PER_ACTOR {
        aliases.push(add(&env, &phone, chat, "ai_delta", "x").await.cursor);
    }
    let end = add(&env, &phone, chat, "assistant", &"x".repeat(PER_ACTOR)).await;
    aliases.push(end.cursor);
    let mut a = Client::connect(&phone).await;
    let mut b = Client::connect(&mac).await;
    for (i, emoji) in EMOJI[..PER_ACTOR].iter().enumerate() {
        react(
            &mut a,
            u32::try_from(i + 1).expect("call ID"),
            chat.0,
            aliases[i],
            emoji,
            true,
            200,
        )
        .await;
        react_as(
            &env.services,
            phone.number,
            chat.0,
            Some(chat.1),
            aliases[i + 1],
            emoji,
            true,
        )
        .await
        .expect("independent bot budget");
    }
    let full = env.events.latest().await.expect("latest");
    react(&mut a, 9, chat.0, end.cursor, EMOJI[PER_ACTOR], true, 429).await;
    assert!(matches!(
        react_as(
            &env.services,
            phone.number,
            chat.0,
            Some(chat.1),
            root.cursor,
            EMOJI[PER_ACTOR],
            true
        )
        .await,
        Err(croffle_engine::Fault::Limited)
    ));
    assert_eq!(env.events.latest().await.expect("latest"), full);
    // Different aliases cannot create another pair or another budget.
    react(&mut b, 1, chat.0, end.cursor, EMOJI[0], true, 200).await;
    react_as(
        &env.services,
        mac.number,
        chat.0,
        Some(chat.1),
        root.cursor,
        EMOJI[0],
        true,
    )
    .await
    .expect("bot retry");
    assert_eq!(env.events.latest().await.expect("latest"), full);
    react(&mut b, 2, chat.0, end.cursor, EMOJI[0], false, 200).await;
    react(&mut a, 10, chat.0, aliases[2], EMOJI[PER_ACTOR], true, 200).await;
    let events = history(&mut a, 11, chat.0).await;
    assert_eq!(actors(message(&events, root.cursor), EMOJI[0]), ["bot"]);
    assert_eq!(
        actors(message(&events, root.cursor), EMOJI[PER_ACTOR]),
        ["user"]
    );

    // Two authenticated sessions racing the same add commit just one delta.
    let concurrent = add(&env, &phone, chat, "user", "Concurrent target").await;
    let args = json!({"session_id":chat.0,"cursor":concurrent.cursor,"emoji":"🇰🇷","on":true});
    let (left, right) = tokio::join!(
        a.invoke(12, v1::RpcMethod::ChatReact, Some(&args)),
        b.invoke(3, v1::RpcMethod::ChatReact, Some(&args)),
    );
    assert_eq!((left.status, right.status), (200, 200));
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.events WHERE kind = 'chat_react' \
         AND CASE WHEN kind = 'chat_react' THEN (text::jsonb->>'of')::bigint END = $1",
    )
    .bind(concurrent.cursor)
    .fetch_one(&env.harness.pool)
    .await
    .expect("pair delta count");
    assert_eq!(count, 1);
    for (i, emoji) in EMOJI[..PER_ACTOR - 2].iter().enumerate() {
        react(
            &mut a,
            13 + u32::try_from(i).expect("call ID"),
            chat.0,
            concurrent.cursor,
            emoji,
            true,
            200,
        )
        .await;
    }
    // One slot remains. Separate, concurrent emojis cannot overfill it.
    let left = json!({"session_id":chat.0,"cursor":concurrent.cursor,"emoji":"🦀","on":true});
    let right = json!({"session_id":chat.0,"cursor":concurrent.cursor,"emoji":"🚀","on":true});
    let (left, right) = tokio::join!(
        a.invoke(20, v1::RpcMethod::ChatReact, Some(&left)),
        b.invoke(4, v1::RpcMethod::ChatReact, Some(&right)),
    );
    let mut statuses = [left.status, right.status];
    statuses.sort();
    assert_eq!(statuses, [200, 429]);
    let events = history(&mut a, 21, chat.0).await;
    assert_eq!(
        message(&events, concurrent.cursor)["chat_reactions"]["reactions"]
            .as_array()
            .expect("bounded reactions")
            .len(),
        PER_ACTOR
    );
    a.close().await;
    b.close().await;
    env.finish().await;
}

#[tokio::test]
async fn rpc_private_reactions_permissions_archive_hidden_and_invalid_targets() {
    let env = Env::start().await;
    let device = Device::owner(&env.harness).await;
    let chat = env.chat(&device, "Permission target").await;
    let other = env.chat(&device, "Other chat").await;
    let user = add(&env, &device, chat, "user", "Visible message").await;
    let elsewhere = add(&env, &device, other, "user", "Elsewhere").await;
    let tool = add(&env, &device, chat, "ai_tool", "/history read").await;
    let mut client = Client::connect(&device).await;
    for (i, cursor) in [0, -1, i64::MAX, elsewhere.cursor, tool.cursor]
        .into_iter()
        .enumerate()
    {
        react(
            &mut client,
            u32::try_from(i + 1).expect("call ID"),
            chat.0,
            cursor,
            "👍",
            true,
            400,
        )
        .await;
    }
    for (i, emoji) in ["x", "👍👍", "🏽", "🇰", "❤︎", "👍 ", ""]
        .into_iter()
        .enumerate()
    {
        react(
            &mut client,
            6 + u32::try_from(i).expect("call ID"),
            chat.0,
            user.cursor,
            emoji,
            true,
            400,
        )
        .await;
    }
    let forged = client
        .invoke(
            13,
            v1::RpcMethod::ChatReact,
            Some(&json!({
                "session_id":chat.0,"cursor":user.cursor,"emoji":"👍","on":true,"by":"bot",
            })),
        )
        .await;
    assert_eq!(forged.status, 400);
    assert!(matches!(
        react_as(
            &env.services,
            device.number,
            chat.0,
            Some(other.1),
            user.cursor,
            "👍",
            true
        )
        .await,
        Err(croffle_engine::Fault::Forbidden)
    ));
    assert!(matches!(
        react_as(
            &env.services,
            i64::MAX,
            chat.0,
            None,
            user.cursor,
            "👍",
            true
        )
        .await,
        Err(croffle_engine::Fault::Unauthorized)
    ));

    let hidden = client
        .invoke(
            14,
            v1::RpcMethod::ChatTreeChange,
            Some(&json!({"op":"hide","id":chat.0,"hidden":true})),
        )
        .await;
    assert_eq!(hidden.status, 200);
    react(&mut client, 15, chat.0, user.cursor, "👍🏽", true, 200).await;
    let still_hidden: bool =
        sqlx::query_scalar("SELECT hidden FROM croffle.sessions WHERE id = $1")
            .bind(chat.0)
            .fetch_one(&env.harness.pool)
            .await
            .expect("hidden chat");
    assert!(still_hidden, "reacting does not reopen a hidden chat");
    let archived = client
        .invoke(
            16,
            v1::RpcMethod::ChatTreeChange,
            Some(&json!({"op":"archive","kind":"chat","id":chat.0,"archived":true})),
        )
        .await;
    assert_eq!(archived.status, 200);
    react(&mut client, 17, chat.0, user.cursor, "👍🏽", false, 400).await;
    let restored = client
        .invoke(
            18,
            v1::RpcMethod::ChatTreeChange,
            Some(&json!({"op":"archive","kind":"chat","id":chat.0,"archived":false})),
        )
        .await;
    assert_eq!(restored.status, 200);
    let folder = client
        .invoke(
            19,
            v1::RpcMethod::ChatTreeChange,
            Some(&json!({"op":"folder","title":"Archived ancestor"})),
        )
        .await;
    assert_eq!(folder.status, 200);
    let folder = value(&folder)["id"].as_i64().expect("folder ID");
    assert_eq!(
        client
            .invoke(
                20,
                v1::RpcMethod::ChatTreeChange,
                Some(&json!({"op":"move","kind":"chat","id":chat.0,"folder_id":folder}))
            )
            .await
            .status,
        200
    );
    assert_eq!(
        client
            .invoke(
                21,
                v1::RpcMethod::ChatTreeChange,
                Some(&json!({"op":"archive","kind":"folder","id":folder,"archived":true}))
            )
            .await
            .status,
        200
    );
    react(&mut client, 22, chat.0, user.cursor, "👍🏽", false, 400).await;

    for (i, (channel, connected, members)) in [
        (true, false, Vec::new()),
        (false, true, Vec::new()),
        (false, false, vec![chat.1, other.1]),
    ]
    .into_iter()
    .enumerate()
    {
        let session: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.sessions (bot_id,is_primary,channel_only,connected_app,members,title) \
             VALUES ($1,false,$2,$3,$4,'Ineligible chat') RETURNING id",
        ).bind(chat.1).bind(channel).bind(connected).bind(members)
            .fetch_one(&env.harness.pool).await.expect("ineligible private chat");
        let target = add(
            &env,
            &device,
            (session, chat.1),
            "user",
            "Not a private direct chat",
        )
        .await;
        react(
            &mut client,
            23 + u32::try_from(i).expect("call ID"),
            session,
            target.cursor,
            "👍",
            true,
            400,
        )
        .await;
        assert!(matches!(
            react_as(
                &env.services,
                device.number,
                session,
                Some(chat.1),
                target.cursor,
                "👍",
                true
            )
            .await,
            Err(croffle_engine::Fault::Invalid)
        ));
    }
    client.close().await;
    env.finish().await;
}

#[tokio::test]
async fn rpc_private_reactions_rewind_undo_and_fork_remap_state_without_cross_chat_changes() {
    let env = Env::start().await;
    let device = Device::owner(&env.harness).await;
    let chat = env.chat(&device, "Branch reactions").await;
    let first = add(&env, &device, chat, "user", "Keep this").await;
    let second = add(&env, &device, chat, "user", "Take this back").await;
    let mut client = Client::connect(&device).await;
    // These deltas come after the fork point but belong to their messages.
    react(&mut client, 1, chat.0, first.cursor, "🎉", true, 200).await;
    react(&mut client, 2, chat.0, second.cursor, "👍", true, 200).await;
    react_as(
        &env.services,
        device.number,
        chat.0,
        Some(chat.1),
        first.cursor,
        "🎉",
        true,
    )
    .await
    .expect("bot state copied too");
    let fork = client
        .invoke(
            3,
            v1::RpcMethod::ChatFork,
            Some(&json!({"session_id":chat.0,"cursor":first.cursor})),
        )
        .await;
    assert_eq!(fork.status, 200);
    let fork = value(&fork)["id"].as_i64().expect("fork ID");
    let copied = history(&mut client, 4, fork).await;
    let target = copied
        .iter()
        .find(|event| event["kind"] == "user")
        .expect("copied target");
    let fork_cursor = target["cursor"].as_i64().expect("copied cursor");
    assert_ne!(fork_cursor, first.cursor);
    let mut by = actors(target, "🎉");
    by.sort();
    assert_eq!(by, ["bot", "user"]);
    for event in copied.iter().filter(|event| event["kind"] == "chat_react") {
        let delta: serde_json::Value =
            serde_json::from_str(event["text"].as_str().expect("delta")).expect("JSON");
        assert_eq!(delta["of"], fork_cursor);
    }
    assert!(copied.iter().all(|event| event["text"] != "Take this back"));
    react(&mut client, 5, chat.0, first.cursor, "🎉", false, 200).await;
    let copied = history(&mut client, 6, fork).await;
    assert_eq!(actors(message(&copied, fork_cursor), "🎉").len(), 2);
    react(&mut client, 7, fork, first.cursor, "🎉", false, 400).await;
    react(&mut client, 8, chat.0, fork_cursor, "🎉", true, 400).await;

    let seen = env.events.latest().await.expect("latest");
    let rewind = client
        .invoke(
            9,
            v1::RpcMethod::ChatRewind,
            Some(&json!({"session_id":chat.0,"cursor":second.cursor,"seen":seen})),
        )
        .await;
    assert_eq!(rewind.status, 200);
    let rewind = value(&rewind)["id"].as_i64().expect("rewind ID");
    let events = history(&mut client, 10, chat.0).await;
    assert_eq!(actors(message(&events, first.cursor), "🎉"), ["bot"]);
    assert!(events.iter().all(|event| event["cursor"] != second.cursor));
    let mut replay = Client::connect(&device).await;
    replay
        .send(
            1,
            CALL_MS,
            Payload::Subscribe(v1::RpcSubscribe {
                after: 0,
                recent: false,
                rooms: false,
            }),
        )
        .await;
    let (events, _) = replay.subscribed(1).await;
    assert!(events.iter().all(|event| event.cursor != second.cursor));
    for event in events.iter().filter(|event| event.kind == "chat_react") {
        let delta: serde_json::Value = serde_json::from_str(&event.text).expect("replayed delta");
        assert_ne!(delta["of"], second.cursor);
    }
    assert!(
        events
            .iter()
            .any(|event| event.kind == "chat_rewound" && event.cursor == rewind)
    );
    replay.close().await;
    react(&mut client, 11, chat.0, second.cursor, "👍", false, 400).await;
    let hidden: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.event_records WHERE session_id = $1 \
         AND kind = 'chat_react' AND hidden_by = $2",
    )
    .bind(chat.0)
    .bind(rewind)
    .fetch_one(&env.harness.pool)
    .await
    .expect("hidden target deltas");
    assert_eq!(hidden, 1);
    let undo = client
        .invoke(
            12,
            v1::RpcMethod::ChatRewindUndo,
            Some(&json!({"session_id":chat.0,"id":rewind})),
        )
        .await;
    assert_eq!(undo.status, 200);
    let events = history(&mut client, 13, chat.0).await;
    assert_eq!(actors(message(&events, second.cursor), "👍"), ["user"]);
    assert_eq!(actors(message(&events, first.cursor), "🎉"), ["bot"]);
    client.close().await;
    env.finish().await;
}

#[tokio::test]
async fn rpc_private_reactions_accept_attached_files_and_imports_without_starting_a_turn() {
    let _uploads = UPLOAD_TESTS.lock().await;
    let env = Env::start().await;
    let device = Device::owner(&env.harness).await;
    let chat = env.chat(&device, "Attachment reactions").await;
    let mut client = Client::connect(&device).await;
    let file = client
        .upload(1, upload(191, "note.txt", "text", 4, 0), b"note")
        .await;
    let target = attach(&device, chat.0, "", &[file], None)
        .await
        .expect("file-only message");
    react(&mut client, 2, chat.0, target, "📎", true, 200).await;
    for (id, kind) in [(3, "import_user"), (4, "import_assistant")] {
        let imported = add(&env, &device, chat, kind, "Imported text").await;
        react(&mut client, id, chat.0, imported.cursor, "🇺🇳", true, 200).await;
    }
    let picture = croffle_engine_core::images::Picture::new("image/png",
        base64::engine::general_purpose::STANDARD.decode(
            "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR42mP4z8AAAAMBAQD3A0FDAAAAAElFTkSuQmCC",
        ).expect("PNG fixture")).expect("decoded picture");
    let mut tx = env.harness.pool.begin().await.expect("image transaction");
    let gallery = croffle_engine::events::append_in(
        &mut tx,
        device.number,
        v1::Event {
            kind: "assistant_images".to_owned(),
            bot_id: chat.1,
            session_id: chat.0,
            image_count: 1,
            ..Default::default()
        },
    )
    .await
    .expect("gallery event");
    croffle_engine_core::images::save(&mut tx, gallery.cursor, &[picture])
        .await
        .expect("gallery picture");
    tx.commit().await.expect("gallery commit");
    env.events.notify();
    react(&mut client, 5, chat.0, gallery.cursor, "🖼️", true, 200).await;
    let events = history(&mut client, 6, chat.0).await;
    assert_eq!(message(&events, target)["file_count"], 1);
    assert_eq!(actors(message(&events, target), "📎"), ["user"]);
    assert_eq!(message(&events, gallery.cursor)["image_count"], 1);
    assert_eq!(actors(message(&events, gallery.cursor), "🖼️"), ["user"]);
    let turns: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.events WHERE session_id = $1 AND kind = 'ai_started'",
    )
    .bind(chat.0)
    .fetch_one(&env.harness.pool)
    .await
    .expect("turns");
    assert_eq!(turns, 1, "only sending the attachment started a turn");
    client.close().await;
    env.finish().await;
}

#[tokio::test]
async fn rpc_private_reactions_are_scoped_to_the_authenticated_workspace() {
    let (harness, _home) = accounts::start().await;
    let alice = Device::owner(&harness).await;
    let bob = alice.invite("bob").await;
    let alice_chat = alice.bot("Alice private bot").await["session_id"]
        .as_i64()
        .expect("Alice chat");
    let bob_chat = bob.bot("Bob private bot").await["session_id"]
        .as_i64()
        .expect("Bob chat");
    let bot: i64 = sqlx::query_scalar("SELECT bot_id FROM croffle.sessions WHERE id = $1")
        .bind(alice_chat)
        .fetch_one(&harness.pool)
        .await
        .expect("Alice bot");
    let target = Events::new(harness.pool.clone())
        .append(
            alice.number,
            v1::Event {
                kind: "user".to_owned(),
                session_id: alice_chat,
                bot_id: bot,
                text: "Private target".to_owned(),
                ..Default::default()
            },
        )
        .await
        .expect("Alice message");
    let mut a = Client::connect(&alice).await;
    let mut b = Client::connect(&bob).await;
    react(&mut a, 1, alice_chat, target.cursor, "👍", true, 200).await;
    react(&mut b, 1, alice_chat, target.cursor, "👍", false, 400).await;
    react(&mut b, 2, bob_chat, target.cursor, "👍", true, 400).await;
    let events = history(&mut a, 2, alice_chat).await;
    assert_eq!(actors(message(&events, target.cursor), "👍"), ["user"]);
    let events = history(&mut b, 3, bob_chat).await;
    assert!(events.iter().all(|event| event["kind"] != "chat_react"));
    a.close().await;
    b.close().await;
    accounts::finish(harness).await;
}

#[tokio::test]
async fn rpc_private_reactions_legacy_aliases_survive_fork_and_utf16_splits() {
    let env = Env::start().await;
    let device = Device::owner(&env.harness).await;
    let chat = env.chat(&device, "Legacy split reactions").await;
    let user = add(&env, &device, chat, "user", "Question").await;
    let root = add(&env, &device, chat, "ai_started", &user.cursor.to_string()).await;
    add(&env, &device, chat, "ai_delta", "😀").await;
    let legacy = add(&env, &device, chat, "ai_delta", "ab").await;
    add(&env, &device, chat, "ai_tool", "/history read").await;
    let second = add(&env, &device, chat, "ai_delta", "second").await;
    let end = add(&env, &device, chat, "assistant", "😀absecond").await;
    let mut client = Client::connect(&device).await;
    react(&mut client, 1, chat.0, end.cursor, "👍", true, 200).await;
    react_as(
        &env.services,
        device.number,
        chat.0,
        Some(chat.1),
        second.cursor,
        "👍",
        true,
    )
    .await
    .expect("bot ending alias");
    react(&mut client, 2, chat.0, root.cursor, "🎉", true, 200).await;
    let events = history(&mut client, 3, chat.0).await;
    let mut by = actors(message(&events, legacy.cursor), "👍");
    by.sort();
    assert_eq!(by, ["bot", "user"]);
    assert_eq!(actors(message(&events, root.cursor), "🎉"), ["user"]);
    let fork = client
        .invoke(
            4,
            v1::RpcMethod::ChatFork,
            Some(&json!({"session_id":chat.0,"cursor":0})),
        )
        .await;
    assert_eq!(fork.status, 200);
    let fork = value(&fork)["id"].as_i64().expect("fork ID");
    let events = history(&mut client, 5, fork).await;
    let anchor = events
        .iter()
        .find(|event| event["kind"] == "ai_delta" && event["text"] == "ab")
        .expect("legacy anchor");
    let anchor = anchor["cursor"].as_i64().expect("anchor cursor");
    let end = events
        .iter()
        .find(|event| event["kind"] == "assistant")
        .expect("copied ending")["cursor"]
        .as_i64()
        .expect("ending cursor");
    let quoted = client
        .invoke(
            6,
            v1::RpcMethod::ChatQuotes,
            Some(&json!({"session_id":fork,"cursors":[anchor]})),
        )
        .await;
    assert_eq!(quoted.status, 200);
    assert_eq!(value(&quoted)["quotes"][0]["text"], "second");
    react(&mut client, 7, fork, end, "👍", false, 200).await;
    react_as(
        &env.services,
        device.number,
        fork,
        Some(chat.1),
        anchor,
        "👍",
        false,
    )
    .await
    .expect("bot removes inherited canonical target");
    let events = history(&mut client, 8, fork).await;
    assert_eq!(
        message(&events, anchor)["chat_reactions"]["reactions"],
        json!([])
    );
    let source = history(&mut client, 9, chat.0).await;
    assert_eq!(actors(message(&source, legacy.cursor), "👍").len(), 2);
    client.close().await;
    env.finish().await;
}
