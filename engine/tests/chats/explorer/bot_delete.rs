//! A device retires a bot and the private chats whose fixed membership
//! includes it. Neither stale requests nor creating a namesake revive them.

use super::*;
use crate::support::accounts::{self, Device};

const DELETE: &str = "/api/bots/delete";
const BOTS: &str = "/api/bots";
const CONFLICT: &str = r#"{"error":"conflict"}"#;

#[tokio::test]
async fn only_an_active_device_can_delete_and_only_in_its_own_workspace() {
    let (harness, _home) = accounts::start().await;
    let owner = Device::owner(&harness).await;
    let member = owner.invite("bob").await;
    owner.bot("One").await;
    let roster = owner.get(BOTS).await;
    let tree = owner.get(TREE).await;
    let id = roster[0]["id"].as_i64().expect("bot ID");
    accounts::repeat_ids(&harness.db, &[("bot_records", id)]).await;
    member.bot("Two").await;
    assert_eq!(member.get(BOTS).await[0]["id"], id);
    let delete = json!({"bot_id":id});
    let body = delete.to_string();
    support::request_with_body(owner.addr, "POST", DELETE, &[JSON], &body)
        .await
        .assert_json(401, r#"{"error":"unauthorized"}"#);
    let (_, node) = crate::support::mcp::pair(&harness, Kind::Node).await;
    let node = format!("Authorization: Bearer {node}");
    let auth = format!("Authorization: Bearer {}", owner.key);
    for headers in [
        &[JSON, node.as_str()][..],
        &[JSON, &auth, "Origin: https://attacker.example.com"],
    ] {
        support::request_with_body(owner.addr, "POST", DELETE, headers, &body)
            .await
            .assert_json(403, r#"{"error":"forbidden"}"#);
    }
    for invalid in [
        json!({}),
        json!({"bot_id":0}),
        json!({"bot_id":-1}),
        json!({"bot_id":i64::MAX}),
        json!({"bot_id":id.to_string()}),
        json!({"bot_id":id,"force":true}),
    ] {
        owner
            .write(DELETE, &invalid)
            .await
            .assert_json(400, INVALID);
    }
    let duplicate = format!(r#"{{"bot_id":{id},"bot_id":{id}}}"#);
    support::request_with_body(owner.addr, "POST", DELETE, &[JSON, &auth], &duplicate)
        .await
        .assert_json(400, INVALID);

    assert_eq!(member.post(DELETE, &delete).await, json!({"ok":true}));
    assert_eq!(member.get(BOTS).await, json!([]));
    assert_eq!(
        member.get(TREE).await,
        json!({"folders":[],"chats":[],"order":[]})
    );
    assert_eq!(owner.get(BOTS).await, roster);
    assert_eq!(owner.get(TREE).await, tree);
    Auth::new(harness.pool.clone())
        .revoke(owner.number)
        .await
        .expect("revoke");
    owner
        .write(DELETE, &delete)
        .await
        .assert_json(401, r#"{"error":"unauthorized"}"#);
    accounts::finish(harness).await;
}

#[tokio::test]
async fn deletion_retires_all_private_chats_of_a_member_but_keeps_history_and_user() {
    let env = Env::start().await;
    let kept = env.direct(env.bot, "Still here").await;
    let expected = env.tree().await;
    let (bot, primary) = env.bot("Robin").await;
    env.profile(bot, PROFILE).await;
    let archived = env.direct(bot, "Archived").await;
    env.change(json!({"op":"archive","kind":"chat","id":archived,"archived":true}))
        .await;
    let group = env.group(env.bot, &[env.bot, bot], "Pair").await;
    let led = env.group(bot, &[bot, env.bot], "Also a pair").await;
    env.reorder(("chat", group), ("chat", kept), true).await;
    let message = user_cursor(&env.say(group, "Old conversation").await);
    let cursor = env.latest().await;
    let delete = json!({"bot_id":bot});
    env.post(DELETE, &delete)
        .await
        .assert_json(200, r#"{"ok":true}"#);
    let changes = env.after(cursor).await;
    assert_eq!(of_kind(&changes, "chat_tree").len(), 1);
    let profiles = of_kind(&changes, "bot_profile_changed");
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].bot_id, bot);
    assert!(profiles[0].text.is_empty());
    let history: String = sqlx::query_scalar("SELECT text FROM croffle.events WHERE cursor = $1")
        .bind(message)
        .fetch_one(&env.pool)
        .await
        .expect("original user message");
    assert_eq!(history, "Old conversation");

    assert_eq!(env.tree().await, expected);
    assert_eq!(env.reopened_tree().await, expected);
    let context = env.documents(env.bot, json!({"op":"context"})).await;
    assert_eq!(context["user"]["content"], PROFILE);
    let after = env.latest().await;
    env.post(DELETE, &delete).await.assert_json(400, INVALID);
    for (path, op) in [("/api/bots/profile", "get"), ("/api/documents", "context")] {
        env.post(path, &json!({"bot_id":bot,"op":op}))
            .await
            .assert_json(400, INVALID);
    }
    env.refused(json!({"op":"chat","bot_id":env.bot,"members":[env.bot,bot],"title":"Again","folder_id":null})).await;
    for id in [primary, archived, group, led] {
        env.refused(json!({"op":"archive","kind":"chat","id":id,"archived":false}))
            .await;
        env.post("/api/chat/history", &json!({"session_id":id,"after":0}))
            .await
            .assert_json(400, INVALID);
        assert_eq!(env.send(id, "stale").await, Err(Fault::Invalid));
    }
    assert_eq!(env.latest().await, after);
    assert_eq!(ending(&env.say(kept, "Still usable").await), "assistant");
    env.finish().await;
}

#[tokio::test]
async fn deleting_the_last_bot_and_reusing_its_name_starts_fresh() {
    let env = Env::start().await;
    env.profile(env.bot, PROFILE).await;
    env.remember(env.bot, "Not for a new bot").await;
    let delete = json!({"bot_id":env.bot});
    let (a, b) = tokio::join!(env.post(DELETE, &delete), env.post(DELETE, &delete));
    let (success, stale) = if a.status == 200 { (a, b) } else { (b, a) };
    success.assert_json(200, r#"{"ok":true}"#);
    // A concurrent request can lose the lock or arrive after the commit.
    if stale.status == 409 {
        stale.assert_json(409, CONFLICT);
    } else {
        stale.assert_json(400, INVALID);
    }
    env.post(DELETE, &delete).await.assert_json(400, INVALID);
    assert_eq!(
        env.reopened_tree().await,
        json!({"folders":[],"chats":[],"order":[]})
    );
    let session = support::create_bot(env.addr(), &env.key, "croffle").await;
    assert_ne!(session, env.session);
    let roster = accounts::parsed(
        support::request(env.addr(), "GET", BOTS, &[&env.bearer()]).await,
        200,
    );
    let new = roster[0]["id"].as_i64().expect("new bot ID");
    assert_ne!(new, env.bot);
    assert_eq!(
        roster,
        json!([{"id":new,"name":"croffle","session_id":session}])
    );
    let context = env.documents(new, json!({"op":"context"})).await;
    assert_eq!(context["user"]["content"], PROFILE);
    assert_eq!(context["memory"]["content"], "");
    assert_eq!(env.send(env.session, "stale").await, Err(Fault::Invalid));
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_turn_in_the_group_blocks_deleting_even_a_silent_member() {
    let env = Env::start().await;
    let (bot, _) = env.bot("Robin").await;
    let room = env.group(env.bot, &[env.bot, bot], "Pair").await;
    env.fakes.plan("claude", TOKEN_A, "hang");
    let start = env.latest().await;
    let task = env.queue(room, "For the lead");
    env.recorded("pid-claude-alpha").await;
    let running = env.after(start).await;
    let turn = of_kind(&running, "ai_started")[0].cursor;
    let before = env.tree().await;
    for id in [env.bot, bot] {
        env.post(DELETE, &json!({"bot_id":id}))
            .await
            .assert_json(409, CONFLICT);
    }
    assert_eq!(env.tree().await, before);
    env.chat.cancel(env.device, room, turn).await.expect("stop");
    assert_eq!(task.await.expect("join"), Ok(()));
    // The turn has ended, but a standalone action can still be pending.
    let approval: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.approvals (session_id, requested_by, action) \
         VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(room)
    .bind(env.device)
    .bind(RISKY)
    .fetch_one(&env.pool)
    .await
    .expect("pending action");
    env.post(DELETE, &json!({"bot_id":bot}))
        .await
        .assert_json(409, CONFLICT);
    sqlx::query("UPDATE croffle.approvals SET state = 'denied', decided_by = $2, decided_at = now() WHERE id = $1")
        .bind(approval).bind(env.device).execute(&env.pool).await.expect("deny action");
    env.post(DELETE, &json!({"bot_id":bot}))
        .await
        .assert_json(200, r#"{"ok":true}"#);
    env.finish().await;
}

#[tokio::test]
async fn an_assigned_channel_blocks_only_its_answering_bot() {
    let env = Env::start().await;
    let (other, _) = env.bot("Robin").await;
    sqlx::query(
        "INSERT INTO croffle.channel_connections (id, sponsor, identity, generation, config) \
                 VALUES (repeat('a', 32), $1, '', repeat('b', 64), $2)",
    )
    .bind(env.device)
    .bind(json!({"name":"Deploys","provider":"incoming","owner":env.bot,"enabled":false}))
    .execute(&env.pool)
    .await
    .expect("assign an incoming webhook");
    let before = env.latest().await;
    env.post(DELETE, &json!({"bot_id":env.bot}))
        .await
        .assert_json(409, CONFLICT);
    assert_eq!(env.latest().await, before);
    env.post(DELETE, &json!({"bot_id":other}))
        .await
        .assert_json(200, r#"{"ok":true}"#);
    assert_eq!(env.order().await, [chat_item(env.session)]);
    env.finish().await;
}
