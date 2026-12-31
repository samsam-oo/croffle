//! Asking a friend's bot on another server, which may be of the last release:
//! then there is one private chat for each bot, and whatever is sent has the
//! format it knows, the yes or no to an offer included.

use super::super::super::questions::{Asker, said};
use super::*;

const ASKING: &str = "/api/asking";
const DRAFT: &str = "He is away until Sunday.";

struct Asking {
    a: Node,
    b: Node,
    guide: Value,
    scout: i64,
    session: i64,
}

impl Asking {
    /// Bob shares Guide with Alice, who asks through Scout. His server is of
    /// the last release.
    async fn start() -> Self {
        let (a, b) = pair().await;
        b.gate.old.store(true, Ordering::SeqCst);
        let session = a.owner().bot("Scout").await["session_id"]
            .as_i64()
            .expect("chat");
        let scout = a.owner().get("/api/bots").await[0]["id"].clone();
        // The numbers of the two servers' bots differ.
        let [_, guide] = bots(b.owner(), ["Journal", "Guide"]).await;
        b.owner().post(SOCIAL, &grant(a.owner(), &[&guide])).await;
        for (node, bot) in [(&a, &scout), (&b, &guide)] {
            let Engine { harness, fakes, .. } = &node.engine;
            configure(node.owner(), &[bot], &harness.pool, fakes, "", TOKEN_A).await;
        }
        rounds(&[&b, &a]).await;
        Self {
            a,
            b,
            guide,
            scout: scout.as_i64().expect("bot ID"),
            session,
        }
    }

    fn asker(&self) -> Asker<'_> {
        Asker {
            state: &self.a.engine.state,
            pool: &self.a.engine.harness.pool,
            device: self.a.owner(),
        }
    }

    async fn ask(&self, text: &str, chat: Option<&str>) -> Value {
        let target = format!("{}:{}", self.b.owner().user, self.guide);
        let mut body = json!({"op":"ask", "target":target, "text":text});
        if let Some(chat) = chat {
            body["chat"] = json!(chat);
        }
        let asker = self.asker();
        let sent = asker.question(self.session, self.scout, &body).await;
        rounds(&[&self.a, &self.b]).await;
        sent
    }

    fn guide_says(&self, answer: &Value) {
        self.b.engine.fakes.review(&answer.to_string());
    }

    async fn kinds(&self, node: &Node, room: &Value) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT m->>'kind' FROM croffle.local_rooms r, \
             jsonb_array_elements(r.timeline->'messages') m WHERE r.id = $1",
        )
        .bind(room.as_str())
        .fetch_all(&node.engine.harness.pool)
        .await
        .expect("kinds")
    }

    async fn finish(self) {
        self.a.finish().await;
        self.b.finish().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_older_server_has_one_private_chat_and_takes_the_yes_it_knows() {
    let mut asking = Asking::start().await;
    asking.guide_says(&json!({"kind":"offer", "language":"en", "draft":""}));
    let first = asking.ask("Is Bob home?", Some("new")).await;
    assert_eq!(first["continued"], false);
    let room = first["chat"].clone();
    assert_eq!(asking.kinds(&asking.a, &room).await, ["message", "offer"]);
    let bob = asking.b.owner();
    assert_eq!(bob.get("/api/inbox").await["items"], json!([]));

    let asker = asking.asker();
    let card = asker.card().await;
    assert_eq!(card["session_id"], asking.session.to_string());
    asking.a.owner().post(ASKING, &said(&card, true)).await;
    rounds(&[&asking.a, &asking.b]).await;
    assert_eq!(asker.card().await["state"], "waiting");
    // Now, and only now, Bob sees that question.
    let review = bob.get(PEOPLE).await;
    let pending = &review["pending"][0];
    assert_eq!(pending["question"], "Is Bob home?");
    let resolve = json!({"op":"resolve", "room":room, "request":pending["request"],
        "action":"direct", "text":DRAFT});
    bob.post(PEOPLE, &resolve).await;
    rounds(&[&asking.b, &asking.a]).await;
    assert_eq!(asker.pass().await, 1);
    assert_eq!(
        asker.texts(asking.session, "friend_result").await,
        [format!("Answer from bob:\n\n> {DRAFT}")]
    );

    // Another private chat would close there, so there is none.
    asking.guide_says(&json!({"kind":"reply", "text":"At noon."}));
    let second = asking.ask("When is lunch?", Some("new")).await;
    assert_eq!(
        second,
        json!({"kind":"sent", "chat":room, "title":"Is Bob home?", "continued":true,
               "only_chat":true})
    );
    assert_eq!(asker.pass().await, 1);
    assert!(
        asking
            .b
            .gate
            .delivered
            .lock()
            .expect("record")
            .iter()
            .all(old_format)
    );

    // Once the server is updated there can be several.
    asking.b.gate.old.store(false, Ordering::SeqCst);
    asking.a.run();
    asking.b.run();
    until("the new version is noticed", async || {
        asking
            .a
            .features(&asking.b)
            .await
            .is_some_and(|features| features.contains(&"asks".into()))
    })
    .await;
    let third = asking.ask("Any news?", Some("new")).await;
    assert_ne!(third["chat"], room);
    assert_eq!(third.get("only_chat"), None);
    until("the second chat is answered", async || {
        rounds(&[&asking.a, &asking.b]).await;
        asking.kinds(&asking.a, &third["chat"]).await == ["message", "reply"]
    })
    .await;
    for node in [&asking.a, &asking.b] {
        for room in [&room, &third["chat"]] {
            let status: String =
                sqlx::query_scalar("SELECT status FROM croffle.local_rooms WHERE id = $1")
                    .bind(room.as_str())
                    .fetch_one(&node.engine.harness.pool)
                    .await
                    .expect("a chat on both servers");
            assert_eq!(status, "active");
        }
    }
    asking.finish().await;
}

/// The room is ordered by the friend's server, and the yes gets lost on the
/// way: the very same one goes out again until it is there.
#[tokio::test]
async fn a_lost_yes_is_repeated_and_the_button_of_an_older_page_still_works() {
    let asking = Asking::start().await;
    let (alice, bob) = (asking.a.owner(), asking.b.owner());
    asking.guide_says(&json!({"kind":"offer", "language":"en", "draft":""}));
    let mut chat = fresh(alice);
    chat["bot_id"] = asking.guide.clone();
    let room = bob.post(SOCIAL, &chat).await["room"].clone();
    rounds(&[&asking.b, &asking.a]).await;
    alice
        .post(PEOPLE, &send(&room, Some(bob), "Is Bob home?", false))
        .await;
    rounds(&[&asking.a, &asking.b]).await;
    let asker = asking.asker();
    let card = asker.card().await;
    assert_eq!(card["shared"], true);
    asking.b.relay.online(false);
    alice.post(ASKING, &said(&card, true)).await;
    asking.a.sql("DELETE FROM croffle.federation_outbox").await;
    asking
        .a
        .sql(
            "UPDATE croffle.room_approvals SET state = 'not_sent', epoch = repeat('0', 32) \
             WHERE post IS NOT NULL",
        )
        .await;
    asking.b.relay.online(true);
    asking
        .a
        .sql("UPDATE croffle.federation_sent SET last_sent = last_sent - 1 WHERE last_sent > 0")
        .await;
    rounds(&[&asking.a, &asking.b, &asking.a]).await;
    rounds(&[&asking.a, &asking.b]).await;
    assert_eq!(
        asking.kinds(&asking.b, &room).await,
        ["message", "offer", "confirm"]
    );
    assert_eq!(asker.card().await["state"], "waiting");

    // As the asker of an older server: no card, only the button.
    alice
        .post(PEOPLE, &send(&room, Some(bob), "And tomorrow?", false))
        .await;
    rounds(&[&asking.a, &asking.b]).await;
    asking
        .a
        .sql("DELETE FROM croffle.asking WHERE status = 'pending'")
        .await;
    let view = alice.get(PEOPLE).await;
    let offer = &super::super::super::room(&view, &room)["messages"][4];
    assert_eq!(offer["kind"], "offer");
    let confirm = json!({"op":"confirm", "room":room, "offer":offer["id"]});
    alice.post(PEOPLE, &confirm).await;
    rounds(&[&asking.a, &asking.b]).await;
    let questions: Vec<Value> = bob.get(PEOPLE).await["pending"]
        .as_array()
        .expect("requests")
        .iter()
        .map(|pending| pending["question"].clone())
        .collect();
    assert_eq!(questions, ["Is Bob home?", "And tomorrow?"]);
    asking.finish().await;
}
