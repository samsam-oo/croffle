//! Editing and deleting posts and reacting to them, on one server. Whatever
//! reads a post has only its latest text, and nothing shows a deleted one
//! again. Other servers are in `federation/link/edits.rs`.

use croffle_engine::db::PgPool;
use croffle_engine::people::{self, log};
use serde_json::Map;

use super::room_files::{cursor, events, photo, picture, stage_picture, with};
use super::room_log::{chat, workspace};
use super::*;
use crate::support::domain::Client;
use crate::support::log as log_client;

const SEARCH: &str = "/api/chat/search";
const TREE: &str = "/api/chat/tree";
const QUOTES: &str = "/api/chat/quotes";
const INBOX: &str = "/api/inbox";

pub(super) fn edit(room: &Value, post: &Value, text: &str) -> Value {
    json!({"op":"edit", "room":room, "post":post, "text":text})
}

pub(super) fn delete(room: &Value, post: &Value) -> Value {
    json!({"op":"delete", "room":room, "post":post})
}

pub(super) fn react(room: &Value, post: &Value, emoji: &str, on: bool) -> Value {
    json!({"op":"react", "room":room, "post":post, "emoji":emoji, "on":on})
}

/// The ID of entry `index` in the document as `viewer` gets it.
pub(super) async fn post_id(viewer: &Device, id: &Value, index: usize) -> Value {
    room(&viewer.get(PEOPLE).await, id)["messages"][index]["id"].clone()
}

/// All that `device` can read of its rooms, as one text: both forms of the
/// chats, the list, what `words` find, the Inbox, the quoted posts and the log.
async fn readable(device: &Device, pool: &PgPool, id: &Value, words: &[&str]) -> String {
    let mut read = device.get(PEOPLE).await.to_string();
    let shown = events(device, pool, id).await;
    let session = chat(pool, id).await.expect("the chat").id;
    let posts: Vec<&Value> = shown.iter().map(|event| &event["post"]["id"]).collect();
    let client = Client::open(device.addr, &device.key, &[]).await;
    let mut page = client.expect("page").with_rooms().await;
    let mut asks = vec![
        ("GET", TREE, Value::Null),
        ("GET", INBOX, Value::Null),
        ("GET", PEOPLE, json!({"log":true})),
        ("POST", QUOTES, json!({"session_id":session, "posts":posts})),
    ];
    asks.extend(words.iter().map(|word| ("POST", SEARCH, json!({"q":word}))));
    for (method, path, body) in asks {
        let answer = page.request(method, path, &body).await;
        assert_eq!(answer.status, 200, "{path}: {}", answer.body);
        read.push_str(&answer.body);
    }
    read.push_str(&json!(shown).to_string());
    // What a page gets that was away since before all of it.
    let log = log_client::Client::open(device.addr).await.with_rooms();
    let (log, replay, _) = log.authenticated(&device.key, 1).await;
    read.push_str(&format!("{replay:?}"));
    log.close().await;
    read
}

/// The cursors that `word` finds for a page of `device` that knows rooms.
async fn found(device: &Device, word: &str) -> Vec<i64> {
    let client = Client::open(device.addr, &device.key, &[]).await;
    let mut page = client.expect("page").with_rooms().await;
    let answer = page.request("POST", SEARCH, &json!({"q":word})).await;
    let answer = parsed(answer, 200);
    let hits = answer["results"].as_array().expect("results").iter();
    hits.map(|hit| hit["cursor"].as_i64().expect("cursor"))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn every_reader_gets_the_latest_text_and_a_deleted_post_never_comes_back() {
    let (harness, _fakes, state) = answers::with_worker().await;
    let (alice, bob, carol) = trio(&harness).await;
    let mut group = dm(&bob);
    group["fresh"] = json!(true);
    let id = &alice.post(SOCIAL, &group).await["room"];
    bob.post(PEOPLE, &send(id, None, "Bring marzipan, @owner", false))
        .await;
    alice
        .post(PEOPLE, &send(id, None, "Which kind?", false))
        .await;
    let first = &post_id(&bob, id, 0).await;
    let second = &post_id(&bob, id, 1).await;
    // Until rooms are read from the log nothing could show it.
    bob.deny(PEOPLE, &edit(id, first, "Bring nougat")).await;
    assert_eq!(log::settle(&state).await, Ok(true));

    let credential = ["The key is sk-", "proj-", &"a1B2c3D4".repeat(8)].concat();
    for (person, refused) in [
        (&alice, edit(id, first, "Mine now")),
        (&alice, delete(id, first)),
        (&carol, react(id, first, "👍", true)),
        (&bob, edit(id, first, " ")),
        (&bob, edit(id, first, &credential)),
        (&bob, edit(id, &json!("f".repeat(32)), "Hi")),
        (&alice, react(id, first, "plain text", true)),
    ] {
        person.deny(PEOPLE, &refused).await;
    }
    let bobs = workspace(&harness, &alice, &bob);
    let alices = &harness.pool;
    let place = async |pool: &PgPool, person: &Device| cursor(&events(person, pool, id).await[0]);
    let activity = |tree: &Value| {
        let chats = tree["chats"].as_array().expect("chats").iter();
        let entry = chats.clone().find(|chat| chat["room"] == *id);
        entry.expect("listed")["activity"].clone()
    };
    let list = async |device: &Device| {
        let client = Client::open(device.addr, &device.key, &[]).await;
        let mut page = client.expect("page").with_rooms().await;
        parsed(page.request("GET", TREE, &Value::Null).await, 200)
    };
    let before = activity(&list(&alice).await);

    // Edited twice: only the last text is anywhere.
    bob.post(PEOPLE, &edit(id, first, "Bring nougat, @owner"))
        .await;
    bob.post(PEOPLE, &edit(id, first, "Bring halva, @owner"))
        .await;
    bob.post(PEOPLE, &edit(id, first, "Bring halva, @owner"))
        .await;
    for on in [true, true, false, true] {
        alice.post(PEOPLE, &react(id, first, "👍", on)).await;
    }
    bob.post(PEOPLE, &react(id, first, "👍", true)).await;
    let edited = async |person: &Device, pool: &PgPool| {
        let shown = events(person, pool, id).await;
        assert_eq!(shown.len(), 2, "changes are no posts: {shown:?}");
        assert_eq!(shown[0]["text"], "Bring halva, @owner");
        let post = &shown[0]["post"];
        assert_eq!(
            (&post["edited"], &post["changed"]),
            (&json!(true), &json!(8))
        );
        assert_eq!(
            post["reactions"],
            json!([{"emoji":"👍", "by":[alice.user, bob.user]}])
        );
        assert!(shown[1]["post"].get("changed").is_none());
        let read = readable(person, pool, id, &["marzipan", "nougat"]).await;
        assert!(
            !read.contains("marzipan") && !read.contains("nougat"),
            "{read}"
        );
        assert!(found(person, "marzipan").await.is_empty());
        // The post is what was found, not the edit.
        assert_eq!(found(person, "halva").await, [place(pool, person).await]);
    };
    tokio::join!(edited(&alice, alices), edited(&bob, &bobs));
    let inbox = alice.get(INBOX).await.to_string();
    assert!(inbox.contains("halva"), "{inbox}");
    assert_eq!(activity(&list(&alice).await), before, "nothing moved");

    // Deleting takes the post and all its texts away, and leaves its place.
    bob.post(PEOPLE, &delete(id, first)).await;
    bob.post(PEOPLE, &delete(id, first)).await;
    for refused in [edit(id, first, "Again"), react(id, first, "🎉", true)] {
        bob.deny(PEOPLE, &refused).await;
    }
    let seat = |person: &Device| expand::seat(person, &[]);
    let joining = expand::expand(
        id,
        &[seat(&alice), seat(&bob)],
        &[seat(&alice), seat(&bob), seat(&carol)],
    );
    alice.post(SOCIAL, &joining).await;
    let carols = workspace(&harness, &alice, &carol);
    let gone = async || {
        let deleted = async |person: &Device, pool: &PgPool| {
            let shown = events(person, pool, id).await;
            assert_eq!(shown.len(), 2);
            assert_eq!(
                (&shown[0]["kind"], &shown[0]["text"]),
                (&json!("post"), &json!(""))
            );
            let place: &Map<String, Value> = shown[0]["post"].as_object().expect("place");
            assert_eq!(place["deleted"], true);
            assert_eq!((&place["id"], &place["author"]), (first, &json!(bob.user)));
            let words = ["marzipan", "nougat", "halva"];
            let read = readable(person, pool, id, &words).await;
            assert!(words.iter().all(|word| !read.contains(word)), "{read}");
            for word in words {
                assert!(found(person, word).await.is_empty(), "{word}");
            }
        };
        tokio::join!(
            deleted(&alice, alices),
            deleted(&bob, &bobs),
            deleted(&carol, &carols),
        );
        // The engine's own copy is as hidden as the others.
        for pool in [alices, &bobs, &carols] {
            let left: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM croffle.chat_events WHERE text ~ 'marzipan|nougat|halva'",
            )
            .fetch_one(pool)
            .await
            .expect("the wide view");
            assert_eq!(left, 0);
        }
    };
    gone().await;
    assert_eq!(activity(&list(&alice).await), before);
    // The last post gone, the one before it is the latest message again.
    alice.post(PEOPLE, &delete(id, second)).await;
    alice.get(PEOPLE).await;
    let listed = list(&alice).await;
    assert_eq!(activity(&listed), before, "deleting moves no chat");
    assert!(!listed.to_string().contains("Which kind?"));

    // Neither comparing the copies nor filling them anew shows it.
    assert_eq!(log::settle(&state).await, Ok(true));
    gone().await;
    for pool in [alices, &bobs, &carols] {
        sqlx::query("UPDATE croffle.session_records SET deleted_at = now() WHERE room IS NOT NULL")
            .execute(pool)
            .await
            .expect("forget the chats of rooms");
    }
    assert_eq!(log::settle(&state).await, Ok(true));
    gone().await;
    // Nothing sets it back, and no undo of a take-back reaches it.
    for sql in [
        "UPDATE croffle.event_records SET deleted_by = 0 WHERE deleted_by > 0",
        "UPDATE croffle.event_records SET deleted_by = deleted_by + 1 WHERE deleted_by > 0",
        "UPDATE croffle.event_records SET deleted_by = 9 WHERE kind = 'post_delete'",
        "UPDATE croffle.event_records SET of_seq = of_seq",
    ] {
        let error = sqlx::query(sql).execute(alices).await.expect_err(sql);
        let code = error.as_database_error().and_then(|error| error.code());
        assert_eq!(code.as_deref(), Some("42501"), "{sql}");
    }
    sqlx::query("UPDATE croffle.event_records SET hidden_by = 0")
        .execute(alices)
        .await
        .expect("undo everything");
    gone().await;
    drop(state);
    finish(harness).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_picture_of_a_deleted_post_is_served_to_nobody() {
    let (harness, _fakes, state) = answers::with_worker().await;
    let (alice, bob, _) = trio(&harness).await;
    let id = &alice.post(SOCIAL, &dm(&bob)).await["room"];
    assert_eq!(log::settle(&state).await, Ok(true));
    let shot = photo(5000);
    let staged = stage_picture(&bob, &shot).await;
    let post = with(send(id, None, "", false), &[&staged], &[]);
    bob.post(PEOPLE, &post).await;
    let bobs = workspace(&harness, &alice, &bob);
    let at = cursor(&events(&alice, &harness.pool, id).await[0]);
    let own = cursor(&events(&bob, &bobs, id).await[0]);
    assert_eq!(picture(&alice, at, 0).await.as_ref(), Ok(&shot));
    let first = &post_id(&bob, id, 0).await;
    // Beside a picture there may be no words, also after an edit.
    bob.post(PEOPLE, &edit(id, first, "Look")).await;
    bob.post(PEOPLE, &edit(id, first, "")).await;
    let shown = events(&alice, &harness.pool, id).await;
    assert_eq!(
        (&shown[0]["text"], &shown[0]["image_count"]),
        (&json!(""), &json!(1))
    );
    bob.post(PEOPLE, &delete(id, first)).await;
    for (person, pool, at) in [(&alice, &harness.pool, at), (&bob, &bobs, own)] {
        let shown = events(person, pool, id).await;
        assert_eq!(shown[0]["image_count"], 0);
        assert!(shown[0]["post"].get("files").is_none());
        assert_eq!(picture(person, at, 0).await, Err(400));
    }
    drop(state);
    finish(harness).await;
}

/// The timeline as the ordering engine has it.
async fn ordered(pool: &PgPool, id: &Value) -> Vec<Value> {
    let posts: Value =
        sqlx::query_scalar("SELECT timeline->'messages' FROM croffle.local_rooms WHERE id = $1")
            .bind(id.as_str())
            .fetch_one(pool)
            .await
            .expect("room");
    posts.as_array().expect("posts").clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn bots_read_only_the_latest_text_and_answer_no_deleted_question() {
    let (harness, fakes, state) = answers::with_worker().await;
    let alice = Device::owner(&harness).await;
    let bob = alice.invite("bob").await;
    friends(&alice, &bob, "bob").await;
    let [guide, maps] = bots(&alice, ["Guide", "Maps"]).await;
    configure(&alice, &[&guide, &maps], &harness.pool, &fakes, "", TOKEN_A).await;
    alice.post(SOCIAL, &grant(&bob, &[&guide, &maps])).await;
    let mut group = dm(&alice);
    group["fresh"] = json!(true);
    group["members"][0]["bot_ids"] = json!([guide, maps]);
    let id = &bob.post(SOCIAL, &group).await["room"];
    assert_eq!(log::settle(&state).await, Ok(true));
    let ask = |text: &str, bots: &[&Value]| {
        let mut post = send(id, None, text, false);
        post["targets"] = bots
            .iter()
            .map(|bot| json!({"user":alice.user, "bot_id":bot}))
            .collect();
        post
    };
    let to_guide = |text: &str| {
        let mut post = send(id, Some(&alice), text, false);
        post["target_bot"] = guide.clone();
        post
    };

    // One message to both bots, edited before either began. The second entry
    // names the same message.
    bob.post(PEOPLE, &send(id, None, "Secret detour", false))
        .await;
    bob.post(PEOPLE, &ask("Which draft trail?", &[&guide, &maps]))
        .await;
    let (detour, second) = (post_id(&bob, id, 0).await, post_id(&bob, id, 2).await);
    bob.post(PEOPLE, &edit(id, &second, "Which dry trail?"))
        .await;
    bob.post(PEOPLE, &delete(id, &detour)).await;
    fakes.review(&json!({"kind":"reply","text":"The river one."}).to_string());
    for _ in 0..3 {
        people::tick(&state).await.expect("the bots answer");
    }
    let turns = fakes.lines("review-codex-alpha");
    assert_eq!(turns.len(), 2, "one turn for each bot");
    for turn in &turns {
        assert!(turn.contains("Which dry trail?"), "{turn}");
        assert!(!turn.contains("draft trail") && !turn.contains("Secret detour"));
    }
    // Another text later is no new question.
    bob.post(PEOPLE, &edit(id, &second, "Which wet trail?"))
        .await;
    people::tick(&state).await.expect("nothing to answer");
    assert_eq!(fakes.lines("review-codex-alpha").len(), 2);
    let answers = ordered(&harness.pool, id).await;
    assert_eq!(answers.iter().filter(|m| m["kind"] == "reply").count(), 2);
    let session = chat(&harness.pool, id).await.expect("logged").id;
    let bots: Vec<_> = answers.iter().filter(|m| m["kind"] == "reply").collect();
    let ids = [&bots[0]["id"], &bots[1]["id"]];
    let request = json!({"session_id":session,"replies":ids});
    let previews = alice.post(QUOTES, &request).await;
    for (i, answer) in bots.iter().enumerate() {
        assert_eq!(
            previews["replies"][i],
            json!({
                "id":answer["id"],"reply_to":answer["reply_to"],
                "adjacent":i == 0,"excerpt":"Which wet trail?"
            })
        );
    }
    bob.post(
        PEOPLE,
        &edit(
            id,
            &second,
            &format!("First\nsecond   {}", "가".repeat(100)),
        ),
    )
    .await;
    people::tick(&state).await.expect("project edit");
    let updated = alice.post(QUOTES, &request).await;
    assert_eq!(
        updated["replies"][1]["excerpt"],
        format!("First second {}", "가".repeat(67))
    );
    let wrong = json!({"session_id":session + 1000,"replies":ids});
    assert_eq!(alice.post(QUOTES, &wrong).await, json!({"replies":[]}));
    // The owner takes back what their bot said, but does not rewrite it.
    let reply = answers
        .iter()
        .find(|m| m["kind"] == "reply")
        .expect("reply")["id"]
        .clone();
    alice.deny(PEOPLE, &edit(id, &reply, "Another")).await;
    bob.deny(PEOPLE, &delete(id, &reply)).await;
    alice.post(PEOPLE, &delete(id, &reply)).await;
    people::tick(&state).await.expect("project withdrawn reply");
    let remaining = alice.post(QUOTES, &request).await;
    assert_eq!(remaining["replies"][0]["id"], ids[1].clone());
    assert_eq!(remaining["replies"][0]["adjacent"], true);
    bob.post(PEOPLE, &delete(id, &second)).await;
    people::tick(&state).await.expect("project deletion");
    assert_eq!(alice.post(QUOTES, &request).await, json!({"replies":[]}));

    // Deleted before a bot began.
    let count = ordered(&harness.pool, id).await.len();
    bob.post(PEOPLE, &to_guide("Never mind this")).await;
    let question = post_id(&bob, id, count).await;
    bob.post(PEOPLE, &delete(id, &question)).await;
    people::tick(&state).await.expect("nothing to answer");
    assert_eq!(fakes.lines("review-codex-alpha").len(), 2);

    // Deleted while the owner has it for review.
    fakes.ask_owner("Perhaps");
    let count = ordered(&harness.pool, id).await.len();
    bob.post(PEOPLE, &to_guide("Is Alice free on Sunday?"))
        .await;
    people::tick(&state).await.expect("the offer");
    let messages = ordered(&harness.pool, id).await;
    let offer = messages.last().expect("offer");
    assert_eq!(offer["kind"], "offer", "{messages:?}");
    bob.post(
        PEOPLE,
        &json!({"op":"confirm", "room":id, "offer":offer["id"]}),
    )
    .await;
    people::tick(&state).await.expect("the review");
    let pending = alice.get(PEOPLE).await["pending"].clone();
    assert_eq!(pending[0]["question"], "Is Alice free on Sunday?");
    let question = post_id(&bob, id, count).await;
    bob.post(PEOPLE, &edit(id, &question, "Is Alice free on Monday?"))
        .await;
    let pending = alice.get(PEOPLE).await["pending"].clone();
    assert_eq!(pending[0]["question"], "Is Alice free on Monday?");
    bob.post(PEOPLE, &delete(id, &question)).await;
    let view = alice.get(PEOPLE).await;
    assert_eq!(view["pending"], json!([]));
    assert!(!view.to_string().contains("Alice free"), "{view}");
    let decide = json!({"op":"resolve", "room":id, "request":pending[0]["request"],
        "action":"direct", "text":"Yes"});
    alice.deny(PEOPLE, &decide).await;
    let inbox = alice.get(INBOX).await.to_string();
    assert!(!inbox.contains("request"), "{inbox}");
    people::tick(&state).await.expect("nothing to answer");
    let messages = ordered(&harness.pool, id).await;
    assert!(messages.iter().all(|m| m["kind"] != "decision"));
    assert_eq!(log::settle(&state).await, Ok(true));
    drop(state);
    finish(harness).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn unicode_and_singleton_bot_reactions_keep_distinct_authority_and_survive_archiving() {
    let (harness, _fakes, state) = answers::with_worker().await;
    let alice = Device::owner(&harness).await;
    let bob = alice.invite("bob").await;
    friends(&alice, &bob, "bob").await;
    let [guide, absent] = bots(&alice, ["Guide", "Absent"]).await;
    let bot = guide.as_i64().expect("bot");
    let mut group = dm(&bob);
    group["fresh"] = json!(true);
    group["bot_id"] = guide.clone();
    let id = &alice.post(SOCIAL, &group).await["room"];
    bob.post(PEOPLE, &send(id, None, "Thanks for the map", false))
        .await;
    assert_eq!(log::settle(&state).await, Ok(true));
    let first = post_id(&bob, id, 0).await;
    let room_id = id.as_str().expect("room");
    let post = first.as_str().expect("post");
    let emoji = ["👩🏽‍💻", "🇰🇷", "🫶🏾", "🍩", "🧑‍🚀", "❤️‍🔥", "🏳️‍🌈", "1️⃣"];
    for emoji in emoji {
        alice.post(PEOPLE, &react(id, &first, emoji, true)).await;
    }
    let limited = alice.write(PEOPLE, &react(id, &first, "🐈", true)).await;
    assert_eq!(limited.status, 429, "{}", limited.body);
    for invalid in ["plain", "👍👍", "🏽", "🇰", "a", ""] {
        alice.deny(PEOPLE, &react(id, &first, invalid, true)).await;
        alice.deny(PEOPLE, &react(id, &first, invalid, false)).await;
    }
    assert!(
        people::edits::react_as_bot(
            &state,
            alice.number,
            room_id,
            absent.as_i64().expect("absent"),
            post,
            emoji[0],
            true,
        )
        .await
        .is_err()
    );
    people::edits::react_as_bot(&state, alice.number, room_id, bot, post, emoji[0], true)
        .await
        .expect("bot reacts as itself");
    people::edits::react_as_bot(&state, alice.number, room_id, bot, post, emoji[0], true)
        .await
        .expect("idempotent");
    people::edits::react_as_bot(&state, alice.number, room_id, bot, post, emoji[1], false)
        .await
        .expect("removing an absent bot pair is idempotent");
    alice.post(PEOPLE, &react(id, &first, emoji[0], true)).await;
    let entry = ordered(&harness.pool, id)
        .await
        .pop()
        .expect("bot reaction");
    assert_eq!(
        (entry["author_bot"].clone(), entry["via_bot"].clone()),
        (guide.clone(), json!(true))
    );
    for on in [true, true, false, false] {
        bob.post(PEOPLE, &react(id, &first, emoji[0], on)).await;
    }
    let bot_actor = format!("{}:{bot}", alice.user);
    let bobs = workspace(&harness, &alice, &bob);
    for (person, pool) in [(&alice, &harness.pool), (&bob, &bobs)] {
        let shown = events(person, pool, id).await;
        let reactions = shown[0]["post"]["reactions"].as_array().expect("reactions");
        let shared = reactions
            .iter()
            .find(|reaction| reaction["emoji"] == emoji[0])
            .expect("emoji");
        assert_eq!(shared["by"], json!([alice.user, bot_actor]));
    }

    // Archiving is presentation, not leaving. A reaction neither restores nor
    // moves the chat, and bot removal cannot erase the person's reaction.
    let session = chat(&harness.pool, id).await.expect("chat").id;
    let mut app = Client::open(alice.addr, &alice.key, &[])
        .await
        .expect("page")
        .with_rooms()
        .await;
    let archive = json!({"op":"archive","kind":"chat","id":session,"archived":true});
    assert_eq!(app.request("POST", TREE, &archive).await.status, 200);
    drop(app);
    people::edits::react_as_bot(&state, alice.number, room_id, bot, post, emoji[0], false)
        .await
        .expect("remove only bot's pair");
    people::edits::react_as_bot(&state, alice.number, room_id, bot, post, emoji[0], false)
        .await
        .expect("idempotent removal under the publication lock");
    assert!(chat(&harness.pool, id).await.expect("chat").archived);
    let shown = events(&bob, &bobs, id).await;
    let reactions = shown[0]["post"]["reactions"].as_array().expect("reactions");
    let shared = reactions
        .iter()
        .find(|reaction| reaction["emoji"] == emoji[0])
        .expect("emoji");
    assert_eq!(shared["by"], json!([alice.user]));
    alice
        .post(PEOPLE, &react(id, &first, emoji[0], false))
        .await;
    alice.post(PEOPLE, &react(id, &first, "🐈", true)).await;

    // Only the bot, not its owner, participates in this private exchange.
    // Its reaction stays as private from its owner as the original question.
    alice.post(SOCIAL, &grant(&bob, &[&guide])).await;
    let private = bob
        .post(
            SOCIAL,
            &json!({"op":"chat","direct":true,"title":"","bot_id":null,
        "members":[{"user":alice.user,"bot_id":guide}]}),
        )
        .await["room"]
        .clone();
    bob.post(
        PEOPLE,
        &send(&private, Some(&alice), "Private question", false),
    )
    .await;
    let private_post = post_id(&bob, &private, 0).await;
    bob.post(PEOPLE, &react(&private, &private_post, "🍩", true))
        .await;
    people::edits::react_as_bot(
        &state,
        alice.number,
        private.as_str().expect("room"),
        bot,
        private_post.as_str().expect("post"),
        "🍩",
        true,
    )
    .await
    .expect("private answering bot");
    alice
        .deny(PEOPLE, &react(&private, &private_post, "🍩", true))
        .await;
    let private_events = events(&bob, &bobs, &private).await;
    assert_eq!(
        private_events[0]["post"]["reactions"],
        json!([{"emoji":"🍩","by":[bob.user, bot_actor]}])
    );
    assert_eq!(log::settle(&state).await, Ok(true));
    assert!(
        chat(&harness.pool, &private)
            .await
            .expect("private replica")
            .channel_only
    );
    for view in [alice.get(PEOPLE).await, alice.get(TREE).await] {
        assert!(!view.to_string().contains("Private question"), "{view}");
        assert!(
            !view
                .to_string()
                .contains(private_post.as_str().expect("post")),
            "{view}"
        );
    }

    bob.post(PEOPLE, &rejoin::close(id)).await;
    assert!(
        people::edits::react_as_bot(&state, alice.number, room_id, bot, post, "🍩", true)
            .await
            .is_err()
    );
    alice.deny(PEOPLE, &react(id, &first, "🍩", true)).await;
    drop(state);
    finish(harness).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn one_person_changes_a_post_only_so_often_and_can_still_delete_it() {
    let (harness, _fakes, state) = answers::with_worker().await;
    let (alice, bob, _) = trio(&harness).await;
    let id = &alice.post(SOCIAL, &dm(&bob)).await["room"];
    bob.post(PEOPLE, &send(id, None, "Hi", false)).await;
    assert_eq!(log::settle(&state).await, Ok(true));
    let first = &post_id(&bob, id, 0).await;
    for round in 0..64 {
        bob.post(PEOPLE, &react(id, first, "👍", round % 2 == 0))
            .await;
    }
    let refused = bob.write(PEOPLE, &react(id, first, "👍", true)).await;
    assert_eq!(refused.status, 429, "{}", refused.body);
    bob.deny(PEOPLE, &edit(id, first, "Hello")).await;
    alice.post(PEOPLE, &react(id, first, "🎉", true)).await;
    bob.post(PEOPLE, &delete(id, first)).await;
    let shown = events(&alice, &harness.pool, id).await;
    assert_eq!(shown[0]["post"]["deleted"], true);
    drop(state);
    finish(harness).await;
}
