//! Pictures and files between servers: a post names them, and the other server
//! fetches them over the link.

use super::super::super::room_files::{
    cursor, events, file, photo, picture, report, stage_file, stage_picture, with,
};
use super::super::super::{expand, room_files};
use super::*;

/// `person` of another server and the owner of `node` become friends.
async fn acquaint(node: &Node, person: &Device, home: &Node, username: &str) {
    let address = format!("{username}@{}", node.domain());
    person.post(SOCIAL, &request(&address)).await;
    rounds(&[home, node]).await;
    node.owner().post(SOCIAL, &action("accept", person)).await;
    rounds(&[node, home]).await;
}

impl Node {
    async fn ready(&self) {
        self.owner().get(PEOPLE).await;
        assert_eq!(people::log::settle(&self.engine.state).await, Ok(true));
    }

    /// Bytes here of the file `id`, whether that is all, and failed attempts.
    async fn stored(&self, id: &Value) -> Option<(i32, bool, i32)> {
        sqlx::query_as(
            "SELECT octet_length(data), source IS NULL, attempts FROM croffle.chat_files \
             WHERE type = 'room' AND name = $1",
        )
        .bind(id.as_str())
        .fetch_optional(&self.engine.harness.pool)
        .await
        .expect("the engine's copy")
    }

    async fn whole(&self, id: &Value) {
        until("the whole file", async || {
            self.stored(id).await.is_some_and(|(_, whole, _)| whole)
        })
        .await;
    }

    /// Changes the first byte of what is here of the file `id`.
    async fn spoil(&self, id: &Value) {
        sqlx::query(
            "UPDATE croffle.chat_files SET data = set_byte(data, 0, get_byte(data, 0) # 1) \
             WHERE type = 'room' AND name = $1",
        )
        .bind(id.as_str())
        .execute(&self.engine.harness.pool)
        .await
        .expect("another content");
    }

    async fn entries(&self, room: &Value) -> Vec<Value> {
        events(self.owner(), &self.engine.harness.pool, room).await
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_photo_and_a_file_arrive_byte_for_byte_also_over_a_link_that_breaks() {
    let (mut a, mut b) = pair().await;
    let room = shared(&a, &b).await;
    a.ready().await;
    b.ready().await;
    a.run();
    b.run();
    linked(&a, &b).await;

    // Slowly enough to break in the middle.
    let shot = photo(3_000_000);
    let id = stage_picture(a.owner(), &shot).await;
    b.relay.slow(true);
    a.relay.slow(true);
    let post = with(send(&room, None, "Look", false), &[&id], &[]);
    a.owner().post(PEOPLE, &post).await;
    until("the post before its photo", async || {
        b.texts(&room).await.len() == 1
    })
    .await;
    let at = cursor(&b.entries(&room).await[0]);
    assert_eq!(
        picture(b.owner(), at, 0).await,
        Err(409),
        "still on its way"
    );
    let mut had = 0;
    let mut before = a.relay.back.load(Ordering::SeqCst);
    for _ in 0..2 {
        // A part of 256 KiB takes 350,000 bytes, and the next one is only
        // asked for once it is there.
        until("the middle of the next part", async || {
            a.relay.back.load(Ordering::SeqCst) > before + 450_000
        })
        .await;
        a.relay.cut();
        until("a part that outlives its link", async || {
            b.stored(&id).await.is_some_and(|(size, whole, _)| {
                assert!(!whole, "too fast to be broken");
                size > had
            })
        })
        .await;
        had = b.stored(&id).await.expect("a part").0;
        before = a.relay.back.load(Ordering::SeqCst);
    }
    a.relay.slow(false);
    b.relay.slow(false);
    b.whole(&id).await;
    until("the photo in the chat", async || {
        picture(b.owner(), at, 0).await.as_ref() == Ok(&shot)
    })
    .await;

    // From the server that does not order the room, with its text.
    let (pdf, text) = report(1_200_000);
    let id = stage_file(b.owner(), ("report.pdf", "pdf"), &pdf, text).await;
    let post = with(send(&room, None, "", false), &[], &[&id]);
    b.owner().post(PEOPLE, &post).await;
    a.whole(&id).await;
    for node in [&a, &b] {
        until("the file's post", async || {
            node.texts(&room).await.len() == 2
        })
        .await;
        let at = cursor(&node.entries(&room).await[1]);
        assert_eq!(file(node.owner(), at, 0).await.as_ref(), Ok(&pdf));
        let own: String =
            sqlx::query_scalar("SELECT extracted FROM croffle.chat_files WHERE event_cursor = $1")
                .bind(at)
                .fetch_one(&node.engine.harness.pool)
                .await
                .expect("the text of the file");
        assert_eq!(own, text);
    }
    a.finish().await;
    b.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_the_announced_content_is_taken_and_it_is_asked_for_again() {
    let (mut a, mut b) = pair().await;
    let room = shared(&a, &b).await;
    a.ready().await;
    b.ready().await;
    a.run();
    b.run();
    linked(&a, &b).await;
    let shot = photo(600_000);
    let id = stage_picture(a.owner(), &shot).await;
    a.relay.online(false);
    let post = with(send(&room, None, "Look", false), &[&id], &[]);
    a.owner().post(PEOPLE, &post).await;
    a.spoil(&id).await;
    a.relay.online(true);
    until("a wrong content", async || {
        b.stored(&id).await.is_some_and(|(_, _, failed)| failed > 0)
    })
    .await;
    let (size, whole, _) = b.stored(&id).await.expect("wanted");
    assert!(!whole);
    assert!(size < 600_000, "a wrong content is not kept");
    let at = cursor(&b.entries(&room).await[0]);
    assert_eq!(picture(b.owner(), at, 0).await, Err(409));
    let copies: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.chat_images")
        .fetch_one(&b.engine.harness.pool)
        .await
        .expect("copies");
    assert_eq!(copies, 0);

    // After too many of them only a person asks again.
    a.spoil(&id).await;
    b.sql("UPDATE croffle.chat_files SET retry_at = 'infinity'")
        .await;
    b.owner()
        .post(PEOPLE, &json!({"op":"fetch", "room":room}))
        .await;
    b.whole(&id).await;
    until("the photo", async || {
        picture(b.owner(), at, 0).await.as_ref() == Ok(&shot)
    })
    .await;
    a.finish().await;
    b.finish().await;
}

/// The answer to `frame` over a link that was taken.
async fn asked(socket: &mut Client, frame: &Value) -> Value {
    let bytes = frame.to_string().into_bytes();
    socket
        .send(Frame::Binary(bytes.into()))
        .await
        .expect("frame");
    let answer = tokio::time::timeout(PATIENCE, socket.next())
        .await
        .expect("an answer");
    let Some(Ok(Frame::Binary(answer))) = answer else {
        panic!("{answer:?}")
    };
    serde_json::from_slice(&answer).expect("JSON")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_server_without_anyone_in_the_room_gets_nothing_of_it() {
    let (a, b) = pair().await;
    let room = shared(&a, &b).await;
    a.ready().await;
    a.sql("UPDATE croffle.federation_sent SET features = '{room_log,live,files}'")
        .await;
    let id = stage_picture(a.owner(), &photo(5000)).await;
    let post = with(send(&room, None, "Look", false), &[&id], &[]);
    a.owner().post(PEOPLE, &post).await;
    let stranger = Stranger::start().await;
    let own = stranger.domain.as_str();
    let mut link = stranger
        .call(a.domain(), own, a.domain())
        .await
        .expect("a proven server");
    let fetch = |at: i64| json!({"fetch":{"room":room, "file":id, "at":at}});
    assert_eq!(asked(&mut link, &fetch(0)).await, json!("no_part"));
    // The same request by the server that is in the room.
    a.sql("INSERT INTO croffle.room_peers (room, domain, history) SELECT room, 'x', 0 FROM croffle.room_peers")
        .await;
    sqlx::query("UPDATE croffle.room_peers SET domain = $1 WHERE domain = 'x'")
        .bind(own)
        .execute(&a.engine.harness.pool)
        .await
        .expect("a member");
    let part = asked(&mut link, &fetch(0)).await;
    assert!(part["part"].is_string(), "{part}");
    assert_eq!(asked(&mut link, &fetch(5000)).await, json!("no_part"));
    let other = json!({"fetch":{"room":room, "file":"ab".repeat(16), "at":0}});
    assert_eq!(asked(&mut link, &other).await, json!("no_part"));
    refused(link, fetch(-1)).await;
    stranger.server.stop().await;
    a.finish().await;
    b.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_older_server_never_sees_a_file_and_the_author_is_told_whose_it_is() {
    let (mut a, mut b) = pair().await;
    let room = shared(&a, &b).await;
    b.gate.old.store(true, Ordering::SeqCst);
    a.ready().await;
    a.run();
    b.run();
    let id = stage_picture(a.owner(), &photo(5000)).await;
    let post = with(send(&room, None, "Look", false), &[&id], &[]);
    let refusal = a.owner().write(PEOPLE, &post).await;
    assert_eq!(refusal.status, 409);
    let refusal: Value = serde_json::from_str(&refusal.body).expect("reason");
    assert_eq!(refusal, json!({"error":"old_server", "people":["bob"]}));
    a.say(&room, "Then without").await;
    until("the text", async || b.texts(&room).await.len() == 1).await;
    let delivered = b.gate.delivered.lock().expect("record").clone();
    assert!(!delivered.is_empty());
    assert!(!json!(delivered).to_string().contains("files"));

    // Once it is updated, the same upload can be sent.
    b.gate.old.store(false, Ordering::SeqCst);
    until("the update is known", async || {
        a.features(&b).await.is_some()
    })
    .await;
    a.owner().post(PEOPLE, &post).await;
    b.whole(&id).await;
    a.finish().await;
    b.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_server_that_joins_after_the_author_left_gets_the_files_from_the_ordering_one() {
    let (mut a, mut b) = pair().await;
    let mut c = Node::new("carol").await;
    let dave = a.owner().invite("dave").await;
    friends(a.owner(), &dave, "dave").await;
    acquaint(&b, &dave, &a, "bob").await;
    acquaint(&c, &dave, &a, "carol").await;
    acquaint(&c, a.owner(), &a, "carol").await;
    let mut trip = fresh(b.owner());
    trip["members"]
        .as_array_mut()
        .expect("members")
        .push(json!({"user":dave.user, "bot_id":null}));
    let room = &a.owner().post(SOCIAL, &trip).await["room"];
    rounds(&[&a, &b]).await;
    for node in [&mut a, &mut b, &mut c] {
        node.ready().await;
        node.run();
    }
    linked(&a, &b).await;
    let shot = photo(400_000);
    let id = stage_picture(b.owner(), &shot).await;
    let post = with(send(room, None, "Look", false), &[&id], &[]);
    b.owner().post(PEOPLE, &post).await;
    a.whole(&id).await;
    b.owner()
        .post(PEOPLE, &json!({"op":"close", "room":room}))
        .await;
    until("bob left", async || {
        let view = a.owner().get(PEOPLE).await;
        !member(super::super::room(&view, room), b.owner())["left_after"].is_null()
    })
    .await;
    b.relay.online(false);

    let known = [expand::seat(a.owner(), &[]), expand::seat(&dave, &[])];
    let all = [
        expand::seat(a.owner(), &[]),
        expand::seat(&dave, &[]),
        expand::seat(c.owner(), &[]),
    ];
    until("carol's server is known", async || {
        a.features(&c).await.is_some()
    })
    .await;
    a.owner()
        .post(SOCIAL, &expand::expand(room, &known, &all))
        .await;
    c.whole(&id).await;
    let source: i64 =
        sqlx::query_scalar("SELECT count(*) FROM croffle.federation_sent WHERE domain = $1")
            .bind(b.domain())
            .fetch_one(&c.engine.harness.pool)
            .await
            .expect("whom carol's server knows");
    assert_eq!(source, 0, "never asked the author's server");
    let at = cursor(&c.entries(room).await[0]);
    assert_eq!(picture(c.owner(), at, 0).await.as_ref(), Ok(&shot));
    let dave_sees =
        room_files::events(&dave, &a.engine.harness.pool.workspace(&dave.user), room).await;
    assert_eq!(
        picture(&dave, cursor(&dave_sees[0]), 0).await.as_ref(),
        Ok(&shot)
    );
    for node in [a, b, c] {
        node.finish().await;
    }
}
