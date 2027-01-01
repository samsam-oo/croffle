//! Edits, deletions and reactions between servers.

use super::super::super::edits::{delete, edit, post_id, react};
use super::super::super::expand::{expand, seat};
use super::super::super::room_files::events;
use super::*;

impl Node {
    async fn settle(&self) {
        self.owner().get(PEOPLE).await;
        assert_eq!(people::log::settle(&self.engine.state).await, Ok(true));
    }

    async fn shown(&self, room: &Value) -> Vec<Value> {
        events(self.owner(), &self.engine.harness.pool, room).await
    }

    /// Whether any view of this server's log still has `text`.
    async fn shows(&self, text: &str) -> bool {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM croffle.chat_events WHERE strpos(text, $1) > 0)",
        )
        .bind(text)
        .fetch_one(&self.engine.harness.pool)
        .await
        .expect("the wide view")
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_edit_a_reaction_and_a_deletion_arrive_also_after_being_offline() {
    let (mut a, mut b) = pair().await;
    let room = &shared(&a, &b).await;
    a.run();
    b.run();
    linked(&a, &b).await;
    a.say(room, "From the ordering server").await;
    until("the first post", async || b.texts(room).await.len() == 1).await;
    b.say(room, "Marzipan from the other").await;
    until("the second post", async || a.texts(room).await.len() == 2).await;
    a.settle().await;
    b.settle().await;
    let first = &post_id(a.owner(), room, 0).await;
    let second = &post_id(b.owner(), room, 1).await;

    // Either server's people change their own posts, never the other's.
    b.owner().deny(PEOPLE, &edit(room, first, "Not mine")).await;
    a.owner().deny(PEOPLE, &delete(room, second)).await;
    a.owner().post(PEOPLE, &edit(room, first, "Edited")).await;
    b.owner()
        .post(PEOPLE, &edit(room, second, "Nougat from the other"))
        .await;
    b.owner()
        .post(PEOPLE, &react(room, first, "👍", true))
        .await;
    for node in [&a, &b] {
        until("edits and the reaction", async || {
            let shown = node.shown(room).await;
            shown[0]["text"] == "Edited"
                && shown[1]["text"] == "Nougat from the other"
                && shown[0]["post"]["reactions"] == json!([{"emoji":"👍", "by":[b.owner().user]}])
        })
        .await;
    }

    // Offline, the other server hides it as soon as it is back.
    a.relay.online(false);
    b.owner().post(PEOPLE, &delete(room, second)).await;
    let waiting = b.unsent(room).await;
    assert_eq!(
        (&waiting[0]["kind"], &waiting[0]["of"]),
        (&json!("delete"), second)
    );
    assert!(a.shows("Nougat").await && b.shows("Nougat").await);
    a.relay.online(true);
    for node in [&a, &b] {
        until("the deletion", async || {
            node.owner().get(PEOPLE).await;
            !node.shows("Nougat").await && !node.shows("Marzipan").await
        })
        .await;
        let shown = node.shown(room).await;
        assert_eq!(shown[1]["post"]["deleted"], true);
        let old = node.owner().get(PEOPLE).await.to_string();
        assert!(
            !old.contains("Nougat") && !old.contains("Marzipan"),
            "{old}"
        );
        node.settle().await;
    }
    until("nothing waits", async || b.unsent(room).await == json!([])).await;

    // The ordering server's own post, while the other one is away.
    b.relay.online(false);
    a.owner().post(PEOPLE, &delete(room, first)).await;
    // The copies follow the post at once, but after its answer.
    until("it is hidden at home", async || !a.shows("Edited").await).await;
    b.relay.online(true);
    until("the second deletion", async || {
        b.owner().get(PEOPLE).await;
        !b.shows("Edited").await && !b.shows("From the ordering").await
    })
    .await;
    assert_eq!(a.texts(room).await.len(), b.texts(room).await.len());
    a.finish().await;
    b.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_server_that_joins_later_never_gets_a_deleted_text() {
    let (mut a, mut b) = pair().await;
    let mut c = Node::new("carol").await;
    super::rejoin::acquaint(&c, a.owner(), &a, "carol").await;
    super::rejoin::acquaint(&c, b.owner(), &b, "carol").await;
    let room = &shared(&a, &b).await;
    for node in [&mut a, &mut b, &mut c] {
        node.run();
    }
    linked(&a, &b).await;
    a.say(room, "Marzipan").await;
    a.settle().await;
    let first = &post_id(a.owner(), room, 0).await;
    a.owner().post(PEOPLE, &edit(room, first, "Nougat")).await;
    a.owner().post(PEOPLE, &delete(room, first)).await;
    a.say(room, "Hello").await;
    until("everything", async || b.texts(room).await.len() == 4).await;
    until("carol's server is known", async || {
        a.features(&c).await.is_some()
    })
    .await;
    let known = [seat(a.owner(), &[]), seat(b.owner(), &[])];
    let all = [
        seat(a.owner(), &[]),
        seat(b.owner(), &[]),
        seat(c.owner(), &[]),
    ];
    a.owner().post(SOCIAL, &expand(room, &known, &all)).await;
    until("the history", async || c.texts(room).await.len() == 4).await;
    c.settle().await;
    let texts = c.texts(room).await;
    assert_eq!(texts[0], "[deleted message]");
    assert!(
        !texts
            .iter()
            .any(|text| text == "Marzipan" || text == "Nougat")
    );
    let shown = c.shown(room).await;
    assert_eq!(shown[0]["post"]["deleted"], true);
    assert_eq!(
        (&shown[0]["text"], &shown[1]["text"]),
        (&json!(""), &json!("Hello"))
    );
    // The room goes on for all three.
    c.say(room, "Hi both").await;
    for node in [&a, &b] {
        until("carol's post", async || node.texts(room).await.len() == 5).await;
    }
    for node in [a, b, c] {
        node.finish().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn edits_only_peers_keep_human_legacy_reactions_until_unicode_and_bot_upgrade() {
    let (mut a, mut b) = pair().await;
    let [guide] = bots(a.owner(), ["Guide"]).await;
    let mut group = fresh(b.owner());
    group["bot_id"] = guide.clone();
    let room = &a.owner().post(SOCIAL, &group).await["room"];
    rounds(&[&a, &b]).await;
    a.sql("UPDATE croffle.federation_sent SET features = '{room_log,live,edits}'")
        .await;
    b.sql("UPDATE croffle.federation_sent SET features = '{room_log,live,edits}'")
        .await;
    a.say(room, "A post for both versions").await;
    a.settle().await;
    let first = post_id(a.owner(), room, 0).await;
    a.owner()
        .post(PEOPLE, &react(room, &first, "👍", true))
        .await;
    let refusal = a
        .owner()
        .write(PEOPLE, &react(room, &first, "👩🏽‍💻", true))
        .await;
    assert_eq!(refusal.status, 409);
    assert_eq!(
        serde_json::from_str::<Value>(&refusal.body).expect("reason"),
        json!({"error":"old_server","people":["bob"]})
    );
    assert!(
        people::edits::react_as_bot(
            &a.engine.state,
            a.owner().number,
            room.as_str().expect("room"),
            guide.as_i64().expect("bot"),
            first.as_str().expect("post"),
            "👍",
            true
        )
        .await
        .is_err()
    );
    let queued: Vec<Vec<String>> = sqlx::query_scalar(
        "SELECT needs FROM croffle.federation_outbox WHERE body->'action'->'messages'->0->>'kind' = 'react'",
    ).fetch_all(&a.engine.harness.pool).await.expect("queued legacy reaction");
    assert_eq!(queued, [vec!["room_log".to_owned(), "edits".to_owned()]]);

    a.sql("UPDATE croffle.federation_sent SET features = '{room_log,live,edits,reactions}'")
        .await;
    b.sql("UPDATE croffle.federation_sent SET features = '{room_log,live,edits,reactions}'")
        .await;
    a.owner()
        .post(PEOPLE, &react(room, &first, "👩🏽‍💻", true))
        .await;
    people::edits::react_as_bot(
        &a.engine.state,
        a.owner().number,
        room.as_str().expect("room"),
        guide.as_i64().expect("bot"),
        first.as_str().expect("post"),
        "👍",
        true,
    )
    .await
    .expect("upgraded bot reaction");
    let needs: Vec<Vec<String>> = sqlx::query_scalar(
        "SELECT needs FROM croffle.federation_outbox WHERE body->'action'->'messages'->0->>'kind' = 'react' \
         AND 'reactions' = ANY(needs)",
    ).fetch_all(&a.engine.harness.pool).await.expect("new reactions fenced on every delivery");
    assert_eq!(
        needs,
        vec![
            vec![
                "room_log".to_owned(),
                "edits".to_owned(),
                "reactions".to_owned()
            ];
            2
        ]
    );
    a.run();
    b.run();
    until("all reaction entries arrive", async || {
        b.texts(room).await.len() == 4
    })
    .await;
    b.settle().await;
    let shown = b.shown(room).await;
    let actor = format!("{}:{}", a.owner().user, guide);
    assert_eq!(
        shown[0]["post"]["reactions"],
        json!([
            {"emoji":"👍","by":[a.owner().user, actor]},
            {"emoji":"👩🏽‍💻","by":[a.owner().user]},
        ])
    );
    a.finish().await;
    b.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_guest_checks_bot_reactions_only_for_its_own_member_pairs() {
    let (mut a, mut b) = pair().await;
    let mut c = Node::new("carol").await;
    befriend(&a, &c, "carol").await;
    befriend(&b, &c, "carol").await;
    for node in [&mut a, &mut b, &mut c] {
        node.run();
    }
    linked(&a, &b).await;
    linked(&a, &c).await;
    linked(&b, &c).await;
    let [guide] = bots(a.owner(), ["Guide"]).await;
    let mut group = fresh(b.owner());
    group["bot_id"] = guide.clone();
    group["members"] = json!([
        {"user":b.owner().user, "bot_id":null},
        {"user":c.owner().user, "bot_id":null}
    ]);
    let room = a.owner().post(SOCIAL, &group).await["room"].clone();
    rounds(&[&a, &b, &c]).await;
    a.say(&room, "For everyone").await;
    for node in [&a, &b, &c] {
        until("the original post reaches every server", async || {
            node.texts(&room).await == ["For everyone"]
        })
        .await;
    }
    a.settle().await;
    let first = post_id(a.owner(), &room, 0).await;
    let unrelated: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.local_grants($1) \
         WHERE owner_id = $2 AND friend_id = $3 AND bot_id = $4",
    )
    .bind(room.as_str().expect("room"))
    .bind(&a.owner().user)
    .bind(&c.owner().user)
    .bind(guide.as_i64().expect("bot"))
    .fetch_one(&b.engine.harness.pool)
    .await
    .expect("guest grant visibility");
    assert_eq!(unrelated, 0);
    for missing_features in [false, true] {
        if missing_features {
            sqlx::query("UPDATE croffle.federation_sent SET features = NULL WHERE domain = $1")
                .bind(c.domain())
                .execute(&b.engine.harness.pool)
                .await
                .expect("third server need not be reachable by the guest");
        }
        people::edits::react_as_bot(
            &a.engine.state,
            a.owner().number,
            room.as_str().expect("room"),
            guide.as_i64().expect("bot"),
            first.as_str().expect("post"),
            "👍",
            !missing_features,
        )
        .await
        .expect("ordering server authorized the bot");
        for node in [&a, &b, &c] {
            let reactions = if missing_features {
                Value::Null
            } else {
                json!([{"emoji":"👍", "by":[format!("{}:{}", a.owner().user, guide)]}])
            };
            until("the bot reaction reaches every server", async || {
                let view = node.owner().get(PEOPLE).await;
                assert_eq!(
                    super::super::super::room(&view, &room)["status"],
                    "active",
                    "server {}",
                    node.domain()
                );
                node.settle().await;
                let shown = node.shown(&room).await;
                shown[0]["post"]["reactions"] == reactions
            })
            .await;
        }
    }
    for node in [a, b, c] {
        node.finish().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn unicode_reaction_history_refuses_an_edits_only_joiner_until_upgrade() {
    let (mut a, mut b) = pair().await;
    let mut c = Node::new("carol").await;
    befriend(&a, &c, "carol").await;
    befriend(&b, &c, "carol").await;
    let room = &shared(&a, &b).await;
    a.run();
    b.run();
    c.run();
    linked(&a, &b).await;
    linked(&a, &c).await;
    linked(&b, &c).await;
    a.say(room, "Earlier").await;
    a.settle().await;
    let first = post_id(a.owner(), room, 0).await;
    a.owner()
        .post(PEOPLE, &react(room, &first, "🇰🇷", true))
        .await;
    until("existing member has the prefix", async || {
        b.texts(room).await.len() == 2
    })
    .await;
    sqlx::query(
        "UPDATE croffle.federation_sent SET features = array_remove(features, 'reactions') WHERE domain = $1",
    )
    .bind(c.domain())
    .execute(&a.engine.harness.pool)
    .await
    .expect("older joining server");
    let known = [seat(a.owner(), &[]), seat(b.owner(), &[])];
    let all = [
        seat(a.owner(), &[]),
        seat(b.owner(), &[]),
        seat(c.owner(), &[]),
    ];
    let joining = expand(room, &known, &all);
    let refusal = a.owner().write(SOCIAL, &joining).await;
    assert_eq!(refusal.status, 409);
    assert_eq!(
        serde_json::from_str::<Value>(&refusal.body).expect("reason"),
        json!({"error":"old_server","people":["carol"]})
    );
    sqlx::query("UPDATE croffle.federation_sent SET features = features || '{reactions}'::text[] WHERE domain = $1")
        .bind(c.domain()).execute(&a.engine.harness.pool).await.expect("upgraded joining server");
    a.owner().post(SOCIAL, &joining).await;
    until("history including its reaction", async || {
        c.texts(room).await.len() == 2
    })
    .await;
    c.settle().await;
    assert_eq!(
        c.shown(room).await[0]["post"]["reactions"],
        json!([{"emoji":"🇰🇷","by":[a.owner().user]}])
    );
    for node in [a, b, c] {
        node.finish().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_older_server_never_sees_a_change_and_the_answer_names_whose_it_is() {
    let (mut a, mut b) = pair().await;
    let room = &shared(&a, &b).await;
    b.gate.old.store(true, Ordering::SeqCst);
    a.say(room, "Hello").await;
    a.settle().await;
    a.run();
    b.run();
    let first = &post_id(a.owner(), room, 0).await;
    for change in [
        edit(room, first, "Edited"),
        delete(room, first),
        react(room, first, "👍", true),
    ] {
        let refusal = a.owner().write(PEOPLE, &change).await;
        assert_eq!(refusal.status, 409);
        let refusal: Value = serde_json::from_str(&refusal.body).expect("reason");
        assert_eq!(refusal, json!({"error":"old_server", "people":["bob"]}));
    }
    a.say(room, "Then without").await;
    until("the text", async || b.texts(room).await.len() == 2).await;
    let delivered = b.gate.delivered.lock().expect("record").clone();
    assert!(!delivered.is_empty());
    for kind in ["\"edit\"", "\"delete\"", "\"react\"", "\"of\""] {
        assert!(!json!(delivered).to_string().contains(kind), "{kind}");
    }
    b.gate.old.store(false, Ordering::SeqCst);
    until("the update is known", async || {
        a.features(&b).await.is_some()
    })
    .await;
    a.owner().post(PEOPLE, &delete(room, first)).await;
    until("the deletion", async || b.texts(room).await.len() == 3).await;
    a.finish().await;
    b.finish().await;
}
