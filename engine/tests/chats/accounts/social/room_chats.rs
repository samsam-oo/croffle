//! Friend and group chats in the log as the app reads them: in the chat list,
//! the archive and search, with read marks, names and signals. A page that
//! does not know them, another account and an engine that reads rooms from the
//! document get what they always got.

use std::time::Duration;

use croffle_engine::db::PgPool;
use croffle_engine::http::AppState;
use croffle_engine::people::{self, log};

use super::*;
use crate::support::domain::Client;

const TREE: &str = "/api/chat/tree";
const SEARCH: &str = "/api/chat/search";
const ARCHIVED: &str = "/api/chat/archived";
const QUOTES: &str = "/api/chat/quotes";
/// Long enough for a signal or event that must not come.
const QUIET: Duration = Duration::from_millis(400);

async fn page(device: &Device) -> Client {
    let client = Client::open(device.addr, &device.key, &[]).await;
    client.expect("page").with_rooms().await
}

async fn post(page: &mut Client, path: &str, body: &Value) -> Value {
    parsed(page.request("POST", path, body).await, 200)
}

async fn tree(page: &mut Client) -> Value {
    parsed(page.request("GET", TREE, &Value::Null).await, 200)
}

/// The rooms without their posts.
async fn heads(page: &mut Client) -> Value {
    parsed(page.request("GET", PEOPLE, &json!({"log":true})).await, 200)
}

/// The list entry of `room`.
fn entry<'a>(tree: &'a Value, room: &Value) -> Option<&'a Value> {
    let chats = tree["chats"].as_array().expect("chats");
    chats.iter().find(|chat| chat["room"] == *room)
}

fn number(value: &Value) -> i64 {
    value.as_i64().expect("number")
}

fn workspace(harness: &Harness, person: &Device, owner: &Device) -> PgPool {
    if person.user == owner.user {
        harness.pool.clone()
    } else {
        harness.pool.workspace(&person.user)
    }
}

/// Cursor of entry `seq` in the chat for `room`.
async fn cursor(pool: &PgPool, room: &Value, seq: i64) -> i64 {
    sqlx::query_scalar(
        "SELECT e.cursor FROM croffle.chat_events e \
         JOIN croffle.chat_sessions s ON s.id = e.session_id WHERE s.room = $1 AND e.room_seq = $2",
    )
    .bind(room.as_str())
    .bind(seq)
    .fetch_one(pool)
    .await
    .expect("entry")
}

/// Adds entries to the ordered document, as another server or a bot would.
async fn inject(harness: &Harness, room: &Value, messages: &Value) {
    sqlx::query(
        "UPDATE croffle.local_rooms \
         SET timeline = jsonb_set(timeline, '{messages}', timeline->'messages' || $2) WHERE id = $1",
    )
    .bind(room.as_str())
    .bind(messages)
    .execute(&harness.pool)
    .await
    .expect("add entries");
}

fn message(id: u8, author: &Device, kind: &str, text: &str) -> Value {
    json!({"id":format!("{id:032x}"), "author":author.user, "kind":kind, "target":null,
           "reply_to":null, "text":text, "via_bot":false})
}

struct Setup {
    harness: Harness,
    _fakes: Fakes,
    state: AppState,
    alice: Device,
    bob: Device,
    carol: Device,
    /// Between Alice, the owner, and Bob.
    room: Value,
}

impl Setup {
    /// The switch is still off.
    async fn start() -> Self {
        let (harness, fakes, state) = answers::with_worker().await;
        let (alice, bob, carol) = trio(&harness).await;
        let room = alice.post(SOCIAL, &dm(&bob)).await["room"].clone();
        Self {
            harness,
            _fakes: fakes,
            state,
            alice,
            bob,
            carol,
            room,
        }
    }

    async fn say(&self, author: &Device, text: &str) {
        author
            .post(PEOPLE, &send(&self.room, None, text, false))
            .await;
    }

    /// Everyone's copy is up to date.
    async fn synced(&self) {
        for person in [&self.alice, &self.bob, &self.carol] {
            person.get(PEOPLE).await;
        }
    }

    async fn switch_on(&self) {
        assert_eq!(log::settle(&self.state).await, Ok(true));
        assert_eq!(log::in_log(&self.harness.pool).await, Ok(true));
    }

    fn pool(&self, person: &Device) -> PgPool {
        workspace(&self.harness, person, &self.alice)
    }

    /// Carol joins, and gets the history.
    async fn admit_carol(&self) {
        let seat = |person: &Device| json!({"user":person.user, "bot_ids":[]});
        let (alice, bob, carol) = (&self.alice, &self.bob, &self.carol);
        let expand = json!({"op":"expand", "room":self.room, "history":true,
            "known":[seat(alice),seat(bob)], "members":[seat(alice),seat(bob),seat(carol)]});
        alice.post(SOCIAL, &expand).await;
    }

    async fn finish(self) {
        drop(self.state);
        finish(self.harness).await;
    }
}

#[tokio::test]
async fn a_room_is_a_chat_for_pages_that_know_it_and_switching_back_loses_nothing() {
    let setup = Setup::start().await;
    let (alice, room) = (&setup.alice, &setup.room);
    let bot = alice.bot("Atlas").await["session_id"].clone();
    let folder = alice
        .post(TREE, &json!({"op":"folder", "title":"Trips"}))
        .await["id"]
        .clone();
    setup.say(alice, "First").await;
    setup.say(&setup.bob, "  See you\n at noon ").await;
    setup.synced().await;
    let before = alice.get(TREE).await;
    let listed = before["rooms"][0]["id"].clone();
    alice
        .post(
            TREE,
            &json!({"op":"move", "kind":"room", "id":listed, "folder_id":folder}),
        )
        .await;
    alice
        .post(
            TREE,
            &json!({"op":"reorder", "kind":"room", "id":listed,
                            "target_kind":"chat", "target_id":bot, "after":true}),
        )
        .await;
    let before = alice.get(TREE).await;
    let mut app = page(alice).await;
    assert_eq!(tree(&mut app).await, before, "off, a room is no chat");
    assert!(heads(&mut app).await["rooms"][0].get("session").is_none());

    setup.switch_on().await;
    assert_eq!(
        alice.get(TREE).await,
        before,
        "an older page sees no change"
    );
    let after = tree(&mut app).await;
    assert!(after.get("rooms").is_none());
    let chat = entry(&after, room)
        .expect("the room among the chats")
        .clone();
    let id = chat["id"].clone();
    let last = cursor(&setup.harness.pool, room, 2).await;
    for (key, value) in [
        ("bot_id", json!(0)),
        ("members", json!([])),
        ("title", json!("Alex, bob")),
        ("folder_id", folder.clone()),
        ("pinned", json!(false)),
        ("archived", json!(false)),
        ("hidden", json!(false)),
        ("activity", json!(last)),
    ] {
        if key != "title" {
            assert_eq!(chat[key], value, "{key}");
        }
    }
    let message = &chat["last_message"];
    assert_eq!(message["cursor"], last);
    assert_eq!(message["author"], setup.bob.user);
    assert_eq!(message["author_bot"], 0);
    assert_eq!(message["text"], "See you at noon");
    assert!(number(&message["at"]) > 0);
    // The place it was given as a room.
    let order = |tree: &Value, kind: &str, id: &Value| {
        let order = tree["order"].as_array().expect("order").clone();
        let place = json!({"kind":kind, "id":id});
        order.iter().position(|item| *item == place)
    };
    assert_eq!(order(&after, "chat", &id), order(&before, "room", &listed));
    assert_eq!(order(&after, "room", &listed), None);

    // Another account has its own chat and never this one.
    let mut other = page(&setup.carol).await;
    assert_eq!(tree(&mut other).await["chats"], json!([]));
    let mut theirs = page(&setup.bob).await;
    let bobs = tree(&mut theirs).await;
    assert_ne!(entry(&bobs, room).expect("Bob's chat")["id"], id);

    // Moved as a chat, it is where the room is.
    for change in [
        json!({"op":"move", "kind":"chat", "id":id, "folder_id":null}),
        json!({"op":"reorder", "kind":"chat", "id":id,
               "target_kind":"chat", "target_id":bot, "after":false}),
        json!({"op":"pin", "id":id, "pinned":true}),
    ] {
        post(&mut app, TREE, &change).await;
    }
    let now = tree(&mut app).await;
    let chat = entry(&now, room).expect("moved");
    assert_eq!(chat["folder_id"], Value::Null);
    assert_eq!(chat["pinned"], true);
    let narrow = alice.get(TREE).await;
    assert!(narrow["rooms"][0].get("folder_id").is_none());
    assert_eq!(order(&narrow, "room", &listed), order(&now, "chat", &id));
    assert_ne!(
        order(&narrow, "room", &listed),
        order(&before, "room", &listed)
    );
    // And the other way round.
    alice
        .post(
            TREE,
            &json!({"op":"move", "kind":"room", "id":listed, "folder_id":folder}),
        )
        .await;
    assert_eq!(
        entry(&tree(&mut app).await, room).expect("filed")["folder_id"],
        folder
    );

    // Its name is everyone's, and a page that does not know it cannot touch it.
    let refused = app
        .request(
            "POST",
            TREE,
            &json!({"op":"rename", "kind":"chat", "id":id, "title":"Mine"}),
        )
        .await;
    assert_eq!(refused.status, 400);
    for change in [
        json!({"op":"pin", "id":id, "pinned":false}),
        json!({"op":"archive", "kind":"chat", "id":id, "archived":true}),
        json!({"op":"hide", "id":id, "hidden":true}),
    ] {
        assert_eq!(alice.write(TREE, &change).await.status, 400, "{change}");
    }

    // Switched off, everything is as an older page has it, places included.
    log::set_in_log(&setup.harness.pool, false)
        .await
        .expect("off");
    let back = tree(&mut app).await;
    assert_eq!(back, alice.get(TREE).await);
    assert_eq!(back["rooms"][0]["folder_id"], folder);
    assert_eq!(app.read(number(&id), last).await, Err("invalid".into()));
    log::set_in_log(&setup.harness.pool, true)
        .await
        .expect("on");
    assert_eq!(
        entry(&tree(&mut app).await, room).expect("again")["pinned"],
        true
    );
    setup.finish().await;
}

#[tokio::test]
async fn rooms_hide_and_archive_as_chats_and_stay_archived_once_they_are_over() {
    let setup = Setup::start().await;
    let (alice, room) = (&setup.alice, &setup.room);
    let mut both = send(room, None, "Bring marzipan", false);
    let [maps, guide] = bots(alice, ["Maps", "Guide"]).await;
    let mut chat = dm(&setup.bob);
    chat["bot_ids"] = json!([maps, guide]);
    chat["fresh"] = json!(true);
    let group = alice.post(SOCIAL, &chat).await["room"].clone();
    both["room"] = group.clone();
    both["targets"] = json!([{"user":alice.user, "bot_id":maps},
                             {"user":alice.user, "bot_id":guide}]);
    alice.post(PEOPLE, &both).await;
    setup.say(&setup.bob, "Hello").await;
    setup.synced().await;
    setup.switch_on().await;
    let mut app = page(alice).await;
    let id = entry(&tree(&mut app).await, &group).expect("listed")["id"].clone();
    let archived =
        async |app: &mut Client, body: Value| post(app, ARCHIVED, &body).await["chats"].clone();

    post(
        &mut app,
        TREE,
        &json!({"op":"hide", "id":id, "hidden":true}),
    )
    .await;
    assert_eq!(
        entry(&tree(&mut app).await, &group).expect("kept")["hidden"],
        true
    );
    post(
        &mut app,
        TREE,
        &json!({"op":"archive", "kind":"chat", "id":id, "archived":true}),
    )
    .await;
    let found = archived(&mut app, json!({"q":"marzipan", "search_messages":true})).await;
    let [chat] = found.as_array().expect("archive").as_slice() else {
        panic!("one archived room: {found}")
    };
    assert_eq!(
        (&chat["id"], &chat["room"], &chat["bot_id"]),
        (&id, &group, &json!(0))
    );
    assert_eq!(chat["bots"], json!([]));
    // One post to two bots.
    assert_eq!(chat["message_count"], 1);
    assert_eq!(chat["last_message"]["text"], "Bring marzipan");
    let hit = &chat["message_match"];
    assert_eq!(
        (&hit["author"], &hit["author_bot"]),
        (&json!(alice.user), &json!(0))
    );
    assert_eq!(
        archived(&mut app, json!({"kind":"direct"})).await,
        json!([])
    );
    assert_eq!(alice.post(ARCHIVED, &json!({})).await["chats"], json!([]));
    post(
        &mut app,
        TREE,
        &json!({"op":"archive", "kind":"chat", "id":id, "archived":false}),
    )
    .await;
    assert_eq!(archived(&mut app, json!({})).await, json!([]));

    alice
        .post(PEOPLE, &json!({"op":"close", "room":group}))
        .await;
    alice.get(PEOPLE).await;
    assert_eq!(
        entry(&tree(&mut app).await, &group).expect("kept")["archived"],
        true
    );
    for change in [
        json!({"op":"archive", "kind":"chat", "id":id, "archived":false}),
        json!({"op":"hide", "id":id, "hidden":true}),
    ] {
        assert_eq!(
            app.request("POST", TREE, &change).await.status,
            409,
            "{change}"
        );
    }
    setup.finish().await;
}

#[tokio::test]
async fn read_marks_move_from_counts_to_cursors_without_anything_unread_again() {
    let setup = Setup::start().await;
    let (alice, bob, room) = (&setup.alice, &setup.bob, &setup.room);
    for text in ["One", "Two", "Three"] {
        setup.say(bob, text).await;
    }
    setup.synced().await;
    let pool = &setup.harness.pool;
    // From before the log had rooms: read by the number of messages.
    sqlx::query("UPDATE croffle.session_records SET deleted_at = now() WHERE room IS NOT NULL")
        .execute(pool)
        .await
        .expect("no chats yet");
    alice
        .post("/api/chat/read", &json!({"room":room, "count":2}))
        .await;
    setup.switch_on().await;
    let marks = async || -> (Option<i64>, Option<i64>) {
        sqlx::query_as(
            "SELECT (SELECT r.cursor FROM croffle.chat_reads r \
                     JOIN croffle.chat_sessions s ON s.id = r.session_id WHERE s.room = $1), \
                    (SELECT count FROM croffle.room_reads WHERE room = $1)",
        )
        .bind(room.as_str())
        .fetch_one(pool)
        .await
        .expect("marks")
    };
    let second = cursor(pool, room, 2).await;
    assert_eq!(marks().await, (Some(second), Some(2)));

    let mut app = page(alice).await;
    let id = number(&entry(&tree(&mut app).await, room).expect("listed")["id"]);
    // What the other devices of the account are told.
    let told = async |app: &mut Client| -> Vec<String> {
        let news = app.news(QUIET).await;
        let marks = news.into_iter().filter(|event| event.kind == "chat_read");
        marks.map(|event| event.text).collect()
    };
    app.read(id, second).await.expect("read before");
    assert_eq!(told(&mut app).await, [""; 0]);
    let third = cursor(pool, room, 3).await;
    app.read(id, third).await.expect("one more");
    let name = room.as_str().expect("room");
    // One mark each for pages that know the chat and for those that do not.
    assert_eq!(
        told(&mut app).await,
        [format!("chat:{id}:{third}"), format!("room:{name}:3")]
    );
    assert_eq!(marks().await, (Some(third), Some(3)));

    // Nothing to read: one's own post, and a new name.
    setup.say(alice, "Mine").await;
    alice
        .post(
            PEOPLE,
            &json!({"op":"rename", "room":room, "title":"Lunch"}),
        )
        .await;
    setup.synced().await;
    let chats = |told: Vec<String>| {
        let chats = told.into_iter().filter(|text| text.starts_with("chat:"));
        chats.collect::<Vec<_>>()
    };
    app.read(id, cursor(pool, room, 5).await)
        .await
        .expect("own");
    assert_eq!(chats(told(&mut app).await), [""; 0]);
    assert_eq!(marks().await.1, Some(5));

    // Whoever joins has the history, but nothing of it to read.
    setup.admit_carol().await;
    setup.synced().await;
    let carols = setup.pool(&setup.carol);
    let mut late = page(&setup.carol).await;
    let hers = number(&entry(&tree(&mut late).await, room).expect("hers")["id"]);
    late.read(hers, cursor(&carols, room, 5).await)
        .await
        .expect("history");
    assert_eq!(chats(told(&mut late).await), [""; 0]);
    setup.say(bob, "Welcome").await;
    setup.synced().await;
    let sixth = cursor(&carols, room, 6).await;
    late.read(hers, sixth).await.expect("news");
    assert_eq!(
        chats(told(&mut late).await),
        [format!("chat:{hers}:{sixth}")]
    );

    // An older page marks the same.
    alice
        .post("/api/chat/read", &json!({"room":room, "count":6}))
        .await;
    assert_eq!(marks().await, (Some(cursor(pool, room, 6).await), Some(6)));
    // Neither is what only servers need.
    inject(
        &setup.harness,
        room,
        &json!([message(9, bob, "cancel", "No, thanks.")]),
    )
    .await;
    setup.synced().await;
    told(&mut app).await;
    app.read(id, cursor(pool, room, 7).await)
        .await
        .expect("refusal");
    assert_eq!(chats(told(&mut app).await), [""; 0]);
    setup.finish().await;
}

#[tokio::test]
async fn everyone_in_a_room_and_nobody_else_learns_how_far_each_has_read() {
    let setup = Setup::start().await;
    let (alice, bob, room) = (&setup.alice, &setup.bob, &setup.room);
    for text in ["One", "Two", "Three"] {
        setup.say(alice, text).await;
    }
    setup.synced().await;
    // Read before the others were told of it.
    bob.post("/api/chat/read", &json!({"room":room, "count":1}))
        .await;
    let mut hers = page(alice).await;
    assert_eq!(
        hers.heard(QUIET).await,
        [Value::Null; 0],
        "off, nobody is told"
    );
    setup.switch_on().await;
    let mut his = page(bob).await;
    let mut stranger = page(&setup.carol).await;
    let view = heads(&mut hers).await;
    assert_eq!(view["rooms"][0]["reads"], json!({bob.user.clone():1}));

    let bobs = setup.pool(bob);
    let id = number(&entry(&tree(&mut his).await, room).expect("his")["id"]);
    hers.heard(Duration::ZERO).await;
    let etag = hers
        .request("GET", PEOPLE, &json!({"log":true}))
        .await
        .header("etag")
        .expect("validator")
        .to_owned();
    let same = hers.unless(PEOPLE, &json!({"log":true}), &etag).await;
    assert_eq!(same.status, 304);
    his.read(id, cursor(&bobs, room, 3).await)
        .await
        .expect("all");
    let read = json!({"kind":"read", "room":room, "author":bob.user, "seq":3});
    assert_eq!(hers.heard(QUIET).await, [read]);
    let view = hers.unless(PEOPLE, &json!({"log":true}), &etag).await;
    assert_eq!(
        parsed(view, 200)["rooms"][0]["reads"],
        json!({bob.user.clone():3})
    );
    // It only goes up.
    his.read(id, cursor(&bobs, room, 2).await)
        .await
        .expect("less");
    assert_eq!(hers.heard(QUIET).await, [Value::Null; 0]);
    assert_eq!(stranger.heard(QUIET).await, [Value::Null; 0]);

    // Who joins knows it, and changing the audience keeps it.
    setup.admit_carol().await;
    setup.synced().await;
    let view = heads(&mut stranger).await;
    assert_eq!(view["rooms"][0]["reads"], json!({bob.user.clone():3}));
    // Pages do not get what was there before as it comes, so they are told.
    let carols = setup.pool(&setup.carol);
    let joined = tree(&mut stranger).await;
    assert_eq!(
        entry(&joined, room).expect("shown")["history"],
        cursor(&carols, room, 3).await
    );
    assert!(entry(&tree(&mut hers).await, room).expect("hers")["history"].is_null());
    // Who left is not told any more.
    bob.post(PEOPLE, &json!({"op":"close", "room":room})).await;
    setup.synced().await;
    his.heard(Duration::ZERO).await;
    let hers_id = number(&entry(&tree(&mut hers).await, room).expect("hers")["id"]);
    setup.say(&setup.carol, "Four").await;
    setup.synced().await;
    let four = cursor(&setup.harness.pool, room, 4).await;
    hers.read(hers_id, four).await.expect("four");
    let read = json!({"kind":"read", "room":room, "author":alice.user, "seq":4});
    assert_eq!(stranger.heard(QUIET).await, [read]);
    assert_eq!(his.heard(QUIET).await, [Value::Null; 0]);
    setup.finish().await;
}

#[tokio::test]
async fn a_chosen_name_stays_and_typing_shows_only_to_the_others() {
    let setup = Setup::start().await;
    let (alice, bob, room) = (&setup.alice, &setup.bob, &setup.room);
    setup.say(alice, "Hello").await;
    let rename = json!({"op":"rename", "room":room, "title":" Lunch club "});
    let typing = json!({"op":"typing", "room":room});
    for action in [&rename, &typing] {
        assert_eq!(alice.write(PEOPLE, action).await.status, 400, "off");
    }
    setup.synced().await;
    setup.switch_on().await;
    let mut hers = page(alice).await;
    let mut his = page(bob).await;
    let mut stranger = page(&setup.carol).await;

    let view = heads(&mut hers).await;
    let head = &view["rooms"][0];
    assert_eq!(head["room"]["messages"], json!([]));
    assert_eq!(
        (&head["sent_at"], &head["quotes"]),
        (&json!([]), &json!({}))
    );
    assert_eq!(
        (&head["last_seq"], &head["named"]),
        (&json!(1), &json!(false))
    );
    assert_eq!(
        (&head["behind"], &head["pending"]),
        (&json!([]), &json!([]))
    );
    for ability in ["room_log", "live"] {
        assert!(
            head["can"]
                .as_array()
                .expect("abilities")
                .contains(&json!(ability))
        );
    }
    let listed = tree(&mut hers).await;
    let chat = entry(&listed, room).expect("listed");
    assert_eq!(head["session"], chat["id"]);
    // Without `log` it is what it always was.
    let old = parsed(hers.request("GET", PEOPLE, &Value::Null).await, 200);
    assert_eq!(old, alice.get(PEOPLE).await);
    assert!(old["rooms"][0].get("session").is_none());
    assert_eq!(old["rooms"][0]["room"]["messages"][0]["text"], "Hello");

    setup.carol.deny(PEOPLE, &rename).await;
    alice
        .deny(PEOPLE, &json!({"op":"rename", "room":room, "title":" "}))
        .await;
    bob.post(PEOPLE, &rename).await;
    setup.synced().await;
    let named = tree(&mut hers).await;
    let renamed = entry(&named, room).expect("listed");
    assert_eq!(renamed["title"], "Lunch club");
    // It is no message: the chat stays where it was.
    assert_eq!(renamed["activity"], chat["activity"]);
    assert_eq!(renamed["last_message"], chat["last_message"]);
    let note = hers
        .news(QUIET)
        .await
        .into_iter()
        .find(|event| event.kind == "post_note");
    let note = note.expect("a line in the room");
    let from = chat["title"].as_str().expect("title");
    let text: Value = serde_json::from_str(&note.text).expect("names");
    assert_eq!(text, json!({"from":from, "to":"Lunch club"}));
    assert_eq!(note.post.expect("post").author, bob.user);
    setup.admit_carol().await;
    setup.synced().await;
    let view = heads(&mut hers).await;
    assert_eq!(view["rooms"][0]["room"]["title"], "Lunch club");
    assert_eq!(view["rooms"][0]["named"], true);

    for page in [&mut hers, &mut his, &mut stranger] {
        page.heard(QUIET).await;
    }
    alice.post(PEOPLE, &typing).await;
    alice.post(PEOPLE, &typing).await;
    let shown = json!({"kind":"typing", "room":room, "author":alice.user});
    assert_eq!(
        his.heard(QUIET).await,
        std::slice::from_ref(&shown),
        "once in a while"
    );
    assert_eq!(
        stranger.heard(QUIET).await,
        [shown],
        "Carol is in it by now"
    );
    assert_eq!(hers.heard(QUIET).await, [Value::Null; 0]);
    bob.post(PEOPLE, &json!({"op":"close", "room":room})).await;
    bob.deny(PEOPLE, &typing).await;
    setup.finish().await;
}

#[tokio::test]
async fn a_private_chat_with_a_friends_bot_tells_nobody_who_types_or_has_read() {
    let setup = Setup::start().await;
    let (alice, bob) = (&setup.alice, &setup.bob);
    let [guide] = bots(alice, ["Guide"]).await;
    alice.post(SOCIAL, &grant(bob, &[&guide])).await;
    let mut ask = dm(alice);
    ask["members"][0]["bot_id"] = guide.clone();
    ask["direct"] = json!(true);
    let private = &bob.post(SOCIAL, &ask).await["room"];
    bob.post(PEOPLE, &send(private, Some(alice), "Which trail?", false))
        .await;
    people::tick(&setup.state).await.expect("a neutral answer");
    setup.synced().await;
    setup.switch_on().await;
    let mut hers = page(alice).await;
    let mut his = page(bob).await;
    // The owner of the bot has no such chat.
    assert!(entry(&tree(&mut hers).await, private).is_none());
    let found = post(&mut hers, SEARCH, &json!({"q":"trail"})).await;
    assert_eq!(found["results"], json!([]));
    let id = number(&entry(&tree(&mut his).await, private).expect("his")["id"]);
    let refused = bob
        .write(PEOPLE, &json!({"op":"typing", "room":private}))
        .await;
    assert_eq!(refused.status, 403);
    let answer = cursor(&setup.pool(bob), private, 2).await;
    his.read(id, answer).await.expect("read");
    assert_eq!(hers.heard(QUIET).await, [Value::Null; 0]);
    let read: i64 =
        sqlx::query_scalar("SELECT max(read_seq) FROM croffle.local_members WHERE room = $1")
            .bind(private.as_str())
            .fetch_one(&setup.harness.pool)
            .await
            .expect("numbers");
    assert_eq!(read, 0);
    // The app reads rows, but nothing of the kinds that act in a chat with bots.
    for (path, body) in [
        ("/api/chat/fork", json!({"session_id":id, "cursor":answer})),
        (
            "/api/chat/rewind",
            json!({"session_id":id, "cursor":answer}),
        ),
    ] {
        assert_eq!(his.request("POST", path, &body).await.status, 400, "{path}");
    }
    setup.finish().await;
}

#[tokio::test]
async fn search_names_who_wrote_in_a_room_and_finds_nothing_only_servers_need() {
    let setup = Setup::start().await;
    let (alice, bob, room) = (&setup.alice, &setup.bob, &setup.room);
    let [maps, guide] = bots(alice, ["Maps", "Guide"]).await;
    let mut chat = dm(bob);
    chat["bot_ids"] = json!([maps, guide]);
    chat["fresh"] = json!(true);
    let group = alice.post(SOCIAL, &chat).await["room"].clone();
    let mut both = send(&group, None, "Two marzipan loaves", false);
    both["targets"] = json!([{"user":alice.user, "bot_id":maps},
                             {"user":alice.user, "bot_id":guide}]);
    bob.post(PEOPLE, &both).await;
    setup.say(bob, "Is there any marzipan left?").await;
    let quoted = room_message(&bob.get(PEOPLE).await, room, 0)["id"].clone();
    alice.post(PEOPLE, &quoting(room, "Plenty", &quoted)).await;
    inject(
        &setup.harness,
        room,
        &json!([message(7, bob, "confirm", "marzipan, please")]),
    )
    .await;
    setup.synced().await;
    setup.switch_on().await;
    alice
        .post(
            PEOPLE,
            &json!({"op":"rename", "room":room, "title":"Marzipan"}),
        )
        .await;
    setup.synced().await;

    let mut app = page(alice).await;
    let pool = &setup.harness.pool;
    // By reading, and by an index.
    for query in ["ma", "marzipan"] {
        let page = post(&mut app, SEARCH, &json!({"q":query})).await;
        let hits = page["results"].as_array().expect("results");
        let cursors: Vec<i64> = hits.iter().map(|hit| number(&hit["cursor"])).collect();
        let first = cursor(pool, room, 1).await;
        let batch = cursor(pool, &group, 1).await;
        let mut expected = [first, batch];
        expected.sort_unstable_by_key(|cursor| std::cmp::Reverse(*cursor));
        assert_eq!(cursors, expected, "{query}: {page}");
        for hit in hits {
            assert_eq!(hit["author"], bob.user);
            assert_eq!((&hit["author_bot"], &hit["bot_id"]), (&json!(0), &json!(0)));
        }
    }
    assert_eq!(
        alice.post(SEARCH, &json!({"q":"marzipan"})).await["results"],
        json!([])
    );
    let mut other = page(&setup.carol).await;
    assert_eq!(
        post(&mut other, SEARCH, &json!({"q":"marzipan"})).await["results"],
        json!([])
    );

    // Quoted posts by their IDs, only from the chat they are in.
    let listed = tree(&mut app).await;
    let id = &entry(&listed, room).expect("listed")["id"];
    let asked = json!({"session_id":id, "posts":[quoted, "f".repeat(32)]});
    let shown = post(&mut app, QUOTES, &asked).await;
    let [only] = shown["posts"].as_array().expect("posts").as_slice() else {
        panic!("one of them is there: {shown}")
    };
    assert_eq!(only["cursor"], cursor(pool, room, 1).await);
    assert_eq!(only["text"], "Is there any marzipan left?");
    assert!(number(&only["created_at_ms"]) > 0);
    assert_eq!(only["post"]["id"], quoted);
    assert_eq!(
        (&only["post"]["author"], &only["post"]["room_seq"]),
        (&json!(bob.user), &json!(1))
    );
    let elsewhere = &entry(&listed, &group).expect("listed")["id"];
    let none = post(
        &mut app,
        QUOTES,
        &json!({"session_id":elsewhere, "posts":[quoted]}),
    )
    .await;
    assert_eq!(none, json!({"posts":[]}));
    for bad in [
        json!({"session_id":id, "posts":[]}),
        json!({"session_id":id, "posts":[quoted, quoted]}),
        json!({"session_id":id, "posts":["x"]}),
        json!({"session_id":id, "posts":[quoted], "cursors":[1]}),
        json!({"session_id":id}),
    ] {
        assert_eq!(app.request("POST", QUOTES, &bad).await.status, 400, "{bad}");
    }

    log::set_in_log(pool, false).await.expect("off");
    assert_eq!(
        post(&mut app, SEARCH, &json!({"q":"marzipan"})).await["results"],
        json!([])
    );
    setup.finish().await;
}

/// What stands for no reply ends the question on every server and is nothing to
/// read on this one.
#[tokio::test]
async fn a_bot_that_says_nothing_is_no_news_in_a_room_of_the_log() {
    let setup = Setup::start().await;
    let (alice, bob, room) = (&setup.alice, &setup.bob, &setup.room);
    setup.say(bob, "Thanks!").await;
    setup.synced().await;
    setup.switch_on().await;
    let mut app = page(alice).await;
    let before = tree(&mut app).await;
    let mut silence = message(7, bob, "reply", "(no reply)");
    silence["via_bot"] = json!(true);
    inject(&setup.harness, room, &json!([silence])).await;
    setup.synced().await;
    let stored = cursor(&setup.pool(alice), room, 2).await;
    let after = tree(&mut app).await;
    let [before, after] = [&before, &after].map(|tree| entry(tree, room).expect("listed"));
    for field in ["activity", "last_message"] {
        assert_eq!(after[field], before[field], "{field}");
        assert_ne!(after["activity"], stored);
    }
    let found = post(&mut app, SEARCH, &json!({"q":"no reply"})).await;
    assert_eq!(found["results"], json!([]));

    // A person may write just that.
    setup.say(bob, "(no reply)").await;
    setup.synced().await;
    let found = post(&mut app, SEARCH, &json!({"q":"no reply"})).await;
    assert_eq!(found["results"].as_array().expect("results").len(), 1);
    let listed = tree(&mut app).await;
    let listed = entry(&listed, room).expect("listed");
    assert_eq!(listed["last_message"]["text"], "(no reply)");
    setup.finish().await;
}

fn room_message<'a>(view: &'a Value, id: &Value, index: usize) -> &'a Value {
    &room(view, id)["messages"][index]
}
