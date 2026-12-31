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
