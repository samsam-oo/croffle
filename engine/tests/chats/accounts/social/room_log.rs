//! Rooms in the chat log: every copy has the entries of the document, once
//! and with exact authors, whatever happened in between, and nothing but the
//! chat itself reads them.

use std::path::{Path, PathBuf};
use std::time::Duration;

use croffle_engine::db::{self, PgPool};
use croffle_engine::people::{self, log};
use croffle_proto::v1::{self, envelope::Payload};
use sqlx::AssertSqlSafe;

use super::*;
use crate::support::log::Client;
use crate::support::{self, TestDb, engine};

/// Time in which a post reaches another account that nothing polls for.
const PROMPT: Duration = Duration::from_secs(1);

#[derive(Debug, PartialEq, sqlx::FromRow)]
pub(super) struct Row {
    room_seq: i64,
    kind: String,
    actor_id: i64,
    bot_id: i64,
    author: String,
    author_bot: i64,
    text: String,
    created_at_ms: i64,
    post: Value,
}

impl Row {
    pub(super) fn author_bot(&self) -> i64 {
        self.author_bot
    }
}

/// The rows of the only chat for `room` in the workspace of `pool`: the
/// account's, or with `ordering` the engine's own.
pub(super) async fn rows(pool: &PgPool, room: &Value, ordering: bool) -> Vec<Row> {
    sqlx::query_as(
        "SELECT e.room_seq, e.kind, e.actor_id, e.bot_id, e.author, e.author_bot, e.text, \
             e.created_at_ms, e.post \
         FROM croffle.chat_events e JOIN croffle.session_records s ON s.id = e.session_id \
         WHERE s.room = $1 AND s.ordering = $2 AND s.deleted_at IS NULL ORDER BY e.cursor",
    )
    .bind(room.as_str())
    .bind(ordering)
    .fetch_all(pool)
    .await
    .expect("read the log")
}

#[derive(Debug, PartialEq, sqlx::FromRow)]
pub(super) struct Chat {
    pub(super) id: i64,
    title: String,
    pub(super) archived: bool,
    pub(super) channel_only: bool,
    folder_id: Option<i64>,
    pub(super) history_end: i64,
}

pub(super) async fn chat(pool: &PgPool, room: &Value) -> Option<Chat> {
    sqlx::query_as(
        "SELECT id, title, archived, channel_only, folder_id, history_end \
         FROM croffle.chat_sessions WHERE room = $1",
    )
    .bind(room.as_str())
    .fetch_optional(pool)
    .await
    .expect("read the chat")
}

/// The account's workspace; that of the owner is the primary one.
pub(super) fn workspace(harness: &Harness, owner: &Device, person: &Device) -> PgPool {
    if person.user == owner.user {
        harness.pool.clone()
    } else {
        harness.pool.workspace(&person.user)
    }
}

/// Compares `rows` with the document that `viewer` gets, by another way than
/// the engine's own verification.
pub(super) fn expect_document(rows: &[Row], viewer: &Value, room: &Value) {
    let copy = copy(viewer, room);
    let messages = copy["room"]["messages"].as_array().expect("messages");
    assert_eq!(rows.len(), messages.len());
    for ((index, row), message) in rows.iter().enumerate().zip(messages) {
        assert_eq!(row.room_seq, index as i64 + 1);
        assert_eq!((row.actor_id, row.bot_id), (0, 0));
        assert_eq!(json!(row.author), message["author"]);
        assert_eq!(json!(row.text), message["text"]);
        // When the ordering engine took it, else when it arrived here.
        let time = message.get("sent_at").unwrap_or(&copy["sent_at"][index]);
        assert_eq!(json!(row.created_at_ms), *time);
        assert_eq!(row.author_bot != 0, message["via_bot"] == true);
        assert_eq!(row.post["id"], message["id"]);
        assert_eq!(row.post["step"], message["kind"]);
        for (key, field) in [
            ("to", "target"),
            ("answers", "reply_to"),
            ("batch", "batch"),
        ] {
            assert_eq!(row.post[key], message[field], "{key}");
        }
        let id = message["id"].as_str().expect("post ID");
        assert_eq!(row.post["quote"], copy["quotes"][id]);
    }
}

/// Undoes what the engine wrote into the log, as if it had never known how.
async fn forget(pool: &PgPool) {
    sqlx::query("UPDATE croffle.session_records SET deleted_at = now() WHERE room IS NOT NULL")
        .execute(pool)
        .await
        .expect("forget the chats of rooms");
}

fn with_bot(owner: &Device, bot: &Value) -> Value {
    let mut chat = dm(owner);
    chat["members"][0]["bot_id"] = bot.clone();
    chat
}

#[tokio::test]
async fn every_copy_has_all_entries_with_exact_bots_whoever_comes_and_goes() {
    let (harness, _fakes, state) = answers::with_worker().await;
    let (alice, bob, carol) = trio(&harness).await;
    let [maps, guide] = bots(&alice, ["Maps", "Guide"]).await;
    alice.post(SOCIAL, &grant(&bob, &[&guide])).await;
    let id = &bob.post(SOCIAL, &with_bot(&alice, &guide)).await["room"];
    bob.post(PEOPLE, &send(id, Some(&alice), "Which trail?", false))
        .await;
    // The answer of the turn that fails without an AI account is neutral.
    people::tick(&state).await.expect("the only bot answers");
    let view = bob.get(PEOPLE).await;
    let asked = &room(&view, id)["messages"][0]["id"];
    bob.post(PEOPLE, &quoting(id, "Or a lake?", asked)).await;
    let view = bob.get(PEOPLE).await;
    let bobs = workspace(&harness, &alice, &bob);
    let early = rows(&bobs, id, false).await;
    expect_document(&early, &view, id);
    // The document of a member with one bot does not say which.
    assert!(room(&view, id)["messages"][1].get("author_bot").is_none());
    assert_eq!(json!(early[0].post["to_bot"]), guide);
    assert_eq!(json!(early[1].author_bot), guide);
    assert_eq!(early[1].post["answers"], *asked);
    assert_eq!(early[2].post["quote"], *asked);

    // A second bot rewrites the document, never the rows.
    let seat = |person: &Device, bots: &[&Value]| json!({"user":person.user, "bot_ids":bots});
    let known = [seat(&alice, &[&guide]), seat(&bob, &[])];
    let members = [
        seat(&alice, &[&maps, &guide]),
        seat(&bob, &[]),
        seat(&carol, &[]),
    ];
    let expand = json!({"op":"expand", "room":id, "known":known, "members":members,
                        "history":true});
    alice.post(SOCIAL, &expand).await;
    let mut all = send(id, None, "Everyone ready?", false);
    all["targets"] = json!([{"user":alice.user, "bot_id":maps},
                            {"user":alice.user, "bot_id":guide}]);
    carol.post(PEOPLE, &all).await;
    let view = bob.get(PEOPLE).await;
    assert_eq!(room(&view, id)["messages"][1]["author_bot"], guide);
    let both = rows(&bobs, id, false).await;
    assert_eq!(both[..3], early);
    expect_document(&both, &view, id);
    assert_eq!(both[3].post["batch"], both[4].post["batch"]);
    assert_eq!(json!(both[3].post["to_bot"]), maps);
    let carols = workspace(&harness, &alice, &carol);
    carol.get(PEOPLE).await;
    assert_eq!(rows(&carols, id, false).await, both);
    assert_eq!(chat(&carols, id).await.expect("shown").history_end, 3);
    assert_eq!(chat(&bobs, id).await.expect("shown").history_end, 0);

    // Whoever left keeps what they had and gets nothing more.
    bob.post(PEOPLE, &json!({"op":"close", "room":id})).await;
    carol
        .post(PEOPLE, &send(id, None, "Then without Bob", false))
        .await;
    bob.get(PEOPLE).await;
    let left = chat(&bobs, id).await.expect("kept");
    assert!(left.archived && !left.channel_only);
    assert_eq!(rows(&bobs, id, false).await, both);

    let check = async || {
        for viewer in [&alice, &carol] {
            let view = viewer.get(PEOPLE).await;
            let pool = workspace(&harness, &alice, viewer);
            expect_document(&rows(&pool, id, false).await, &view, id);
        }
        let view = alice.get(PEOPLE).await;
        expect_document(&rows(&harness.pool, id, true).await, &view, id);
        assert_eq!(rows(&bobs, id, false).await, both);
        assert_eq!(rows(&harness.pool, id, true).await[..5], both);
    };
    assert_eq!(log::settle(&state).await, Ok(true));
    check().await;
    // Rooms from before the log had them: the same history from scratch, for
    // Bob's frozen document even with a bot that got its number later.
    for pool in [&harness.pool, &bobs, &carols] {
        forget(pool).await;
    }
    assert_eq!(log::settle(&state).await, Ok(true));
    check().await;
    drop(state);
    finish(harness).await;
}

#[tokio::test]
async fn a_bot_that_joins_while_its_room_is_copied_keeps_its_number() {
    let (harness, _fakes, state) = answers::with_worker().await;
    let (alice, bob, carol) = trio(&harness).await;
    let [guide] = bots(&carol, ["Guide"]).await;
    carol.post(SOCIAL, &grant(&bob, &[&guide])).await;
    let id = &alice.post(SOCIAL, &dm(&bob)).await["room"];
    alice.post(PEOPLE, &send(id, None, "Hello", false)).await;
    alice.get(PEOPLE).await;

    // The check waits for Alice's room, and what came meanwhile is there when
    // it gets it.
    let pool = harness.pool.clone();
    let mut held = pool.begin().await.expect("transaction");
    sqlx::query("SELECT FROM croffle.people_rooms WHERE id = $1 FOR UPDATE")
        .bind(id.as_str())
        .execute(&mut *held)
        .await
        .expect("hold the room");
    let settling = tokio::spawn({
        let state = state.clone();
        async move { log::settle(&state).await }
    });
    support::blocks(&pool, &mut held).await;
    let seat = |person: &Device, bots: &[&Value]| json!({"user":person.user, "bot_ids":bots});
    let known = [seat(&alice, &[]), seat(&bob, &[])];
    let joined = [seat(&alice, &[]), seat(&bob, &[]), seat(&carol, &[])];
    let brought = [seat(&alice, &[]), seat(&bob, &[]), seat(&carol, &[&guide])];
    let expand = |known: &[Value], members: &[Value]| json!({"op":"expand", "room":id, "known":known, "members":members, "history":true});
    bob.post(SOCIAL, &expand(&known, &joined)).await;
    carol.post(SOCIAL, &expand(&joined, &brought)).await;
    bob.post(PEOPLE, &send(id, Some(&carol), "Which trail?", false))
        .await;
    // With its version, as a delivery does: those of the posts here may wait
    // for the room too, and would else add to it what it already has.
    sqlx::query(
        "UPDATE croffle.people_rooms p SET timeline = r.timeline, past = r.past, \
             past_count = r.past_count, sent_at = r.sent_at, local_version = m.version \
         FROM croffle.local_rooms r JOIN croffle.local_members m ON m.room = r.id \
         WHERE r.id = p.id AND m.user_id = p.me AND p.id = $1",
    )
    .bind(id.as_str())
    .execute(&mut *held)
    .await
    .expect("deliver");
    held.commit().await.expect("release");
    assert_eq!(settling.await.expect("the check"), Ok(true));

    let copied = rows(&pool, id, false).await;
    assert_eq!(copied.len(), 2);
    assert_eq!(json!(copied[1].post["to_bot"]), guide);
    assert_eq!(log::settle(&state).await, Ok(true));
    assert_eq!(log::in_log(&pool).await, Ok(true));
    drop(state);
    drop(pool);
    finish(harness).await;
}

#[tokio::test]
async fn an_interrupted_or_wrong_copy_is_repaired_and_the_switch_waits_for_it() {
    let (harness, _fakes, state) = answers::with_worker().await;
    let alice = Device::owner(&harness).await;
    let bob = alice.invite("bob").await;
    friends(&alice, &bob, "bob").await;
    let id = &alice.post(SOCIAL, &dm(&bob)).await["room"];
    for text in ["One", "Two", "Three"] {
        alice.post(PEOPLE, &send(id, None, text, false)).await;
    }
    // The deliveries that the posts started would else bring back the times.
    alice.get(PEOPLE).await;
    bob.get(PEOPLE).await;
    // History whose times this engine never knew.
    let admin = harness.db.pool().await;
    let mut unknown = admin.begin().await.expect("transaction");
    for sql in [
        // The engine never changes a post in place, so the copies start anew.
        "UPDATE croffle.local_members SET delivered = -1",
        "UPDATE croffle.local_rooms SET sent_at = '{0,0,0}'",
        "UPDATE croffle.local_rooms SET timeline = jsonb_set(timeline, '{messages}', ( \
             SELECT jsonb_agg(m - 'sent_at' ORDER BY n) \
             FROM jsonb_array_elements(timeline->'messages') WITH ORDINALITY AS e (m, n)))",
    ] {
        sqlx::query(sql)
            .execute(&mut *unknown)
            .await
            .expect("unknown times");
    }
    unknown.commit().await.expect("unknown times");
    admin.close().await;
    let bobs = workspace(&harness, &alice, &bob);
    alice.get(PEOPLE).await;
    bob.get(PEOPLE).await;
    let pool = &harness.pool;
    assert_eq!(log::in_log(pool).await, Ok(false));

    // A copy that ended after its first entry goes on after it.
    forget(pool).await;
    forget(&bobs).await;
    let partial = async |text: &str| {
        sqlx::query(
            "WITH chat AS (INSERT INTO croffle.session_records (is_primary, room, title) \
                 VALUES (false, $1, 'Partial') RETURNING id) \
             INSERT INTO croffle.event_records (actor_id, kind, bot_id, session_id, approval_id, \
                 text, created_at_ms, room_seq, author, author_bot, post) \
             SELECT DISTINCT ON (e.room_seq) 0, e.kind, 0, chat.id, 0, coalesce($2, e.text), 0, \
                 e.room_seq, e.author, e.author_bot, e.post \
             FROM chat, croffle.event_records e WHERE e.room_seq = 1",
        )
        .bind(id.as_str())
        .bind((!text.is_empty()).then_some(text))
        .execute(pool)
        .await
        .expect("half a copy");
    };
    partial("").await;
    let half = chat(pool, id).await.expect("half a copy").id;
    assert_eq!(log::settle(&state).await, Ok(true));
    let whole = chat(pool, id).await.expect("whole copy");
    assert_eq!(whole.id, half);
    assert_ne!(whole.title, "Partial");
    let view = alice.get(PEOPLE).await;
    let stored = rows(pool, id, false).await;
    expect_document(&stored, &view, id);
    assert!(stored.iter().all(|row| row.created_at_ms == 0));
    assert_eq!(rows(&bobs, id, false).await, stored);
    assert_eq!(log::in_log(pool).await, Ok(true));

    // The log deletes nothing: a wrong chat makes place for a new one, and
    // reading goes back to the document until all copies agree again.
    forget(pool).await;
    partial("Never said").await;
    let wrong = chat(pool, id).await.expect("wrong copy").id;
    assert_eq!(log::settle(&state).await, Ok(false));
    assert_eq!(log::in_log(pool).await, Ok(false));
    assert_ne!(chat(pool, id).await.expect("new copy").id, wrong);
    assert_eq!(rows(pool, id, false).await, stored);
    assert_eq!(log::settle(&state).await, Ok(true));
    assert_eq!(log::in_log(pool).await, Ok(true));

    // Switched off by hand it stays off, and both forms are still written.
    log::set_in_log(pool, false).await.expect("back");
    alice.post(PEOPLE, &send(id, None, "Four", false)).await;
    bob.get(PEOPLE).await;
    assert_eq!(rows(&bobs, id, false).await.len(), 4);
    assert_eq!(log::settle(&state).await, Ok(true));
    assert_eq!(log::in_log(pool).await, Ok(false));
    assert!(log::set_in_log(&bobs, true).await.is_err());
    log::set_in_log(pool, true).await.expect("and on");
    assert_eq!(log::in_log(pool).await, Ok(true));

    // Two at once add nothing twice.
    forget(pool).await;
    forget(&bobs).await;
    let (first, second) = tokio::join!(log::settle(&state), log::settle(&state));
    assert_eq!((first, second), (Ok(true), Ok(true)));
    assert_eq!(rows(pool, id, false).await.len(), 4);

    // Closing archives; its folder goes along and can still be deleted.
    let folder = alice
        .post("/api/chat/tree", &json!({"op":"folder", "title":"Trips"}))
        .await["id"]
        .clone();
    let roster: i64 =
        sqlx::query_scalar("SELECT roster_id FROM croffle.people_rooms WHERE id = $1")
            .bind(id.as_str())
            .fetch_one(pool)
            .await
            .expect("list ID");
    let filing = json!({"op":"move", "kind":"room", "id":roster, "folder_id":folder});
    alice.post("/api/chat/tree", &filing).await;
    let filed = chat(pool, id).await.expect("filed");
    assert_eq!(json!(filed.folder_id), folder);
    sqlx::query("DELETE FROM croffle.chat_folders")
        .execute(pool)
        .await
        .expect("delete the folder");
    assert_eq!(chat(pool, id).await.expect("loose").folder_id, None);
    alice.post(PEOPLE, &json!({"op":"close", "room":id})).await;
    for (viewer, pool) in [(&alice, pool), (&bob, &bobs)] {
        viewer.get(PEOPLE).await;
        assert!(chat(pool, id).await.expect("closed").archived);
    }
    assert_eq!(log::settle(&state).await, Ok(true));
    drop(state);
    finish(harness).await;
}

pub(super) async fn rooms_in_log(harness: &Harness, choice: &str) -> (bool, String) {
    let (url, _) = harness.db.url_with_password();
    let output = engine::run(&["rooms-in-log", choice], &[("DATABASE_URL", &url)]).await;
    (output.status.success(), engine::stdout(&output).to_owned())
}

#[tokio::test]
async fn the_operator_switches_back_for_good_and_on_only_when_all_copies_agree() {
    let (harness, _fakes, state) = answers::with_worker().await;
    let alice = Device::owner(&harness).await;
    let bob = alice.invite("bob").await;
    friends(&alice, &bob, "bob").await;
    let id = &alice.post(SOCIAL, &dm(&bob)).await["room"];
    alice
        .post(PEOPLE, &send(id, None, "Secret plan", false))
        .await;
    bob.get(PEOPLE).await;
    assert_eq!(log::settle(&state).await, Ok(true));
    let agreed = "rooms 1: copied 1, verified 1, differing 0\n";
    assert_eq!(
        rooms_in_log(&harness, "status").await,
        (true, format!("in log: on (set by the engine)\n{agreed}"))
    );
    let off = "in log: off (set by the operator)\n";
    assert_eq!(rooms_in_log(&harness, "off").await, (true, off.into()));
    assert_eq!(log::settle(&state).await, Ok(true));
    assert_eq!(
        rooms_in_log(&harness, "status").await,
        (true, format!("{off}{agreed}"))
    );

    // One copy says something else; showing it repairs nothing.
    let bobs = harness.pool.workspace(&bob.user);
    forget(&bobs).await;
    let missing = format!("{off}rooms 1: copied 0, verified 0, differing 0\n");
    assert_eq!(rooms_in_log(&harness, "on").await, (false, missing));
    let (wrong, _) = crate::support::rooms::friend_post(&bobs, "Never said").await;
    sqlx::query("UPDATE croffle.session_records SET deleted_at = now() WHERE id = $1")
        .bind(wrong)
        .execute(&bobs)
        .await
        .expect("put the post aside");
    sqlx::query(
        "WITH chat AS (INSERT INTO croffle.session_records (is_primary, room, title) \
             VALUES (false, $1, 'Wrong') RETURNING id) \
         INSERT INTO croffle.event_records (actor_id, kind, bot_id, session_id, approval_id, \
             text, room_seq, author, post) \
         SELECT 0, e.kind, 0, chat.id, 0, e.text, 1, e.author, e.post \
         FROM chat, croffle.event_records e WHERE e.session_id = $2",
    )
    .bind(id.as_str())
    .bind(wrong)
    .execute(&bobs)
    .await
    .expect("a wrong copy");
    let differing = format!(
        "{off}rooms 1: copied 1, verified 0, differing 1\ndiffering {}\n",
        id.as_str().expect("room ID")
    );
    for choice in ["status", "on"] {
        let shown = rooms_in_log(&harness, choice).await;
        assert_eq!(shown, (choice == "status", differing.clone()));
    }
    assert_eq!(log::in_log(&harness.pool).await, Ok(false));
    // The engine replaces the copy and still leaves the choice alone.
    assert_eq!(log::settle(&state).await, Ok(false));
    assert_eq!(log::settle(&state).await, Ok(true));
    assert_eq!(log::in_log(&harness.pool).await, Ok(false));
    let on = "in log: on (set by the operator)\n";
    assert_eq!(rooms_in_log(&harness, "on").await, (true, on.into()));
    assert_eq!(log::in_log(&harness.pool).await, Ok(true));
    drop(state);
    finish(harness).await;
}

/// The next event of a room, or nothing for as long as one may take.
async fn posted(client: &mut Client) -> Option<v1::Event> {
    let next = async {
        loop {
            if let Payload::Event(event) = client.next().await
                && event.post.is_some()
            {
                return event;
            }
        }
    };
    tokio::time::timeout(PROMPT, next).await.ok()
}

#[tokio::test]
async fn a_post_reaches_the_other_accounts_pages_at_once_but_only_those_that_ask() {
    // No account's worker runs here, so nothing polls.
    let (harness, _home) = start().await;
    let (alice, bob, carol) = trio(&harness).await;
    let id = &alice.post(SOCIAL, &dm(&bob)).await["room"];
    alice.post(PEOPLE, &send(id, None, "Earlier", false)).await;
    bob.get(PEOPLE).await;
    let open = async |device: &Device, rooms: bool| {
        let client = Client::open(device.addr).await;
        let client = if rooms { client.with_rooms() } else { client };
        client.authenticated(&device.key, 0).await
    };
    let (mut knowing, replay, ready) = open(&bob, true).await;
    assert!(ready.rooms);
    let texts = |events: &[v1::Event]| {
        let posts = events.iter().filter(|event| event.post.is_some());
        posts.map(|event| event.text.clone()).collect::<Vec<_>>()
    };
    assert_eq!(texts(&replay), ["Earlier"]);
    // A page of before would refuse the field and lose its connection.
    let (mut older, replay, ready) = open(&bob, false).await;
    assert!(!ready.rooms);
    assert!(texts(&replay).is_empty());
    let (mut stranger, replay, _) = open(&carol, true).await;
    assert!(texts(&replay).is_empty());

    alice.post(PEOPLE, &send(id, None, "Now", false)).await;
    let event = posted(&mut knowing).await.expect("well before a poll");
    assert_eq!((event.kind.as_str(), event.text.as_str()), ("post", "Now"));
    assert_eq!((event.actor_id, event.bot_id), (0, 0));
    let post = event.post.expect("post");
    assert_eq!((post.room_seq, post.author), (2, alice.user.clone()));
    assert_eq!(posted(&mut older).await, None);
    assert_eq!(posted(&mut stranger).await, None);

    let bobs = harness.pool.workspace(&bob.user);
    let shown = chat(&bobs, id).await.expect("shown").id;
    let page = bob
        .post("/api/chat/history", &json!({"session_id":shown, "after":0}))
        .await;
    let events = page["events"].as_array().expect("events");
    assert_eq!(events.len(), 2);
    assert_eq!(events[1]["post"]["room_seq"], 2);
    assert_eq!(events[1]["post"]["author"], alice.user);
    assert!(events[1]["post"].get("to").is_none());

    // Who joins sees everything in the chat, but is told none of it as new.
    let seat = |person: &Device| json!({"user":person.user, "bot_ids":[]});
    let expand = json!({"op":"expand", "room":id, "history":true,
        "known":[seat(&alice),seat(&bob)], "members":[seat(&alice),seat(&bob),seat(&carol)]});
    alice.post(SOCIAL, &expand).await;
    bob.post(PEOPLE, &send(id, None, "Welcome", false)).await;
    assert_eq!(
        posted(&mut stranger).await.expect("the first news").text,
        "Welcome"
    );
    let carols = harness.pool.workspace(&carol.user);
    assert_eq!(rows(&carols, id, false).await.len(), 3);
    for client in [knowing, older, stranger] {
        client.close().await;
    }
    finish(harness).await;
}

#[tokio::test]
async fn a_private_exchange_shows_only_to_the_asker_and_posts_reach_no_other_reader() {
    const MARK: &str = "marzipan";
    let (harness, _fakes, state) = answers::with_worker().await;
    let (alice, bob, _) = trio(&harness).await;
    let [guide] = bots(&alice, ["Guide"]).await;
    alice.post(SOCIAL, &grant(&bob, &[&guide])).await;
    let mut ask = with_bot(&alice, &guide);
    ask["direct"] = json!(true);
    let private = &bob.post(SOCIAL, &ask).await["room"];
    let question = format!("Any {MARK} left?");
    bob.post(PEOPLE, &send(private, Some(&alice), &question, false))
        .await;
    let shared = &alice.post(SOCIAL, &dm(&bob)).await["room"];
    for person in [&alice, &bob] {
        person
            .post(PEOPLE, &send(shared, None, &format!("Buy {MARK}"), false))
            .await;
    }
    alice.get(PEOPLE).await;
    bob.get(PEOPLE).await;
    assert_eq!(log::settle(&state).await, Ok(true));

    let bobs = harness.pool.workspace(&bob.user);
    assert!(!chat(&bobs, private).await.expect("shown").channel_only);
    let worker = chat(&harness.pool, private).await.expect("kept");
    assert!(worker.channel_only, "the owner has no such chat");
    alice
        .deny(
            "/api/chat/history",
            &json!({"session_id":worker.id, "after":0}),
        )
        .await;
    let client = Client::open(alice.addr).await.with_rooms();
    let (client, replay, _) = client.authenticated(&alice.key, 0).await;
    client.close().await;
    // The engine's own copy of the shared chat is in this workspace as well.
    let posts = replay.iter().filter(|event| event.post.is_some());
    assert_eq!(posts.count(), 2);

    for (person, pool) in [(&alice, &harness.pool), (&bob, &bobs)] {
        for sql in [
            "SELECT count(*) FROM croffle.events WHERE text LIKE '%marzipan%'",
            "SELECT count(*) FROM croffle.sessions WHERE bot_id IS NULL",
        ] {
            let found: i64 = sqlx::query_scalar(sql)
                .fetch_one(pool)
                .await
                .expect("narrow view");
            assert_eq!(found, 0, "{sql}");
        }
        for path in ["/api/chat/tree", "/api/chat/archived", "/api/chat/hidden"] {
            let answer = person.read(path).await;
            assert!(!answer.body.contains(MARK), "{path}");
        }
        let found = person.post("/api/chat/search", &json!({"q":MARK})).await;
        assert!(!found.to_string().contains("Buy"), "{found}");
        let shown = chat(pool, shared).await.expect("shown").id;
        for (path, body) in [
            ("/api/chat/fork", json!({"chat":shown, "cursor":1})),
            ("/api/chat/rewind", json!({"chat":shown, "cursor":1})),
        ] {
            person.deny(path, &body).await;
        }
    }
    drop(state);
    finish(harness).await;
}

#[tokio::test]
async fn an_upgrade_keeps_every_event_and_guards_the_new_columns() {
    let db = TestDb::create().await;
    let pool = db.pool().await;
    let migrator = db::migrator();
    let before = migrator
        .iter()
        .take_while(|migration| migration.description != "room posts")
        .last()
        .expect("a version without rooms in the log")
        .version;
    migrator
        .run_to(before, pool.raw())
        .await
        .expect("migrate to it");
    let id = "cd".repeat(16);
    let message = |n: i32| {
        json!({"id":format!("{n:032}"), "author":"a".repeat(32), "kind":"message", "target":null,
               "reply_to":null, "text":"Hi", "via_bot":false})
    };
    let timeline = json!({"id":id, "title":"Plans", "host":"a".repeat(32), "status":"active",
                          "members":[], "messages":[message(1), message(2)]});
    sqlx::query("INSERT INTO croffle.local_rooms (id, timeline) VALUES ($1, $2)")
        .bind(&id)
        .bind(&timeline)
        .execute(&pool)
        .await
        .expect("a room");
    sqlx::raw_sql(
        "INSERT INTO croffle.devices (kind, key_hash) VALUES ('device', decode(repeat('aa', 32), 'hex')); \
         INSERT INTO croffle.bots (name, created_by) SELECT 'Alpha', id FROM croffle.devices; \
         INSERT INTO croffle.sessions (bot_id) SELECT id FROM croffle.bots; \
         INSERT INTO croffle.events (actor_id, kind, bot_id, session_id, approval_id, text) \
             SELECT d.id, 'user', s.bot_id, s.id, 0, 'Hello' \
             FROM croffle.devices d, croffle.sessions s;",
    )
    .execute(&pool)
    .await
    .expect("a chat with a bot");
    let snapshot = async |view: &str| -> Value {
        sqlx::query_scalar(AssertSqlSafe(format!(
            "SELECT jsonb_agg(to_jsonb(v)) FROM croffle.{view} v"
        )))
        .fetch_one(&pool)
        .await
        .expect("read a view")
    };
    let before = [snapshot("events").await, snapshot("sessions").await];
    db::migrate(&pool).await.expect("upgrade");
    assert_eq!(
        [snapshot("events").await, snapshot("sessions").await],
        before
    );
    let wide = snapshot("chat_events").await;
    assert_eq!(wide[0]["text"], "Hello");
    assert_eq!(wide[0]["room_seq"], 0);
    let last: i64 = sqlx::query_scalar("SELECT last_seq FROM croffle.local_rooms")
        .fetch_one(&pool)
        .await
        .expect("last number");
    assert_eq!(last, 2);

    let (session, cursor) = crate::support::rooms::friend_post(&pool, "Hi").await;
    let refused = async |sql: String| {
        let error = sqlx::query(AssertSqlSafe(sql.clone()))
            .execute(&pool)
            .await
            .expect_err(&sql);
        let error = error.as_database_error().and_then(|error| error.code());
        error.expect("SQLSTATE").into_owned()
    };
    for column in [
        "room_seq",
        "author",
        "author_bot",
        "post",
        "workspace_id",
        "of_seq",
    ] {
        let sql = format!("UPDATE croffle.event_records SET {column} = {column}");
        assert_eq!(refused(sql).await, "42501", "{column}");
    }
    let row = |actor: i64, kind: &str, seq: i64, author: &str, post: &str| {
        format!(
            "INSERT INTO croffle.event_records (actor_id, kind, bot_id, session_id, approval_id, \
                 text, room_seq, author, post) \
             VALUES ({actor}, '{kind}', 0, {session}, 0, '', {seq}, {author}, {post})"
        )
    };
    let author = "repeat('a', 32)";
    let post = |id: &str| format!("jsonb_build_object('id', repeat('{id}', 32))");
    let device: i64 = sqlx::query_scalar("SELECT id FROM croffle.devices")
        .fetch_one(&pool)
        .await
        .expect("device");
    for (sql, code) in [
        // Nothing of a post without all of it, and no post as anything else.
        (row(0, "post", 0, "NULL", "NULL"), "23514"),
        (row(0, "post", 2, "NULL", &post("c")), "23514"),
        (row(0, "post", 2, author, "NULL"), "23514"),
        (row(0, "post", 2, author, "'{}'"), "23514"),
        (row(0, "user", 2, author, &post("c")), "23514"),
        (row(device, "post", 2, author, &post("c")), "23514"),
        (row(0, "user", 0, "NULL", "NULL"), "23514"),
        // A number and a post ID are taken once.
        (row(0, "post", 1, author, &post("c")), "23505"),
        (row(0, "post", 2, author, &post("b")), "23505"),
        // A chat has a bot or a room, and a room one chat.
        (
            "INSERT INTO croffle.session_records (is_primary) VALUES (false)".into(),
            "23503",
        ),
        (
            "INSERT INTO croffle.session_records (is_primary, bot_id, room) \
             SELECT false, id, repeat('e', 32) FROM croffle.bots"
                .into(),
            "23514",
        ),
        (
            "INSERT INTO croffle.session_records (is_primary, room) VALUES (false, repeat('d', 32))"
                .into(),
            "23505",
        ),
        (
            "UPDATE croffle.session_records SET room = repeat('e', 32) WHERE room IS NOT NULL"
                .into(),
            "55000",
        ),
    ] {
        assert_eq!(refused(sql.clone()).await, code, "{sql}");
    }
    let narrow: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.events WHERE cursor = $1")
        .bind(cursor)
        .fetch_one(&pool)
        .await
        .expect("narrow view");
    assert_eq!(narrow, 0);
    pool.close().await;
    db.drop_database().await;
}

/// Files that may read the entries of rooms, or name the tables behind the
/// narrow views. Explicit user-selected # chat references are the sole model
/// ingress exception: an ordinary private direct turn may read a currently
/// visible room under its workspace's authority, rechecked for every read.
/// Automatic recall and learning still never read room entries, nor does
/// anything that names or files chats.
const WIDE: &[&str] = &[
    // The chat screen.
    "crates/core/src/events.rs",
    "crates/core/src/events/posts.rs",
    // The pictures and files of an event, for the app alone.
    "crates/core/src/images.rs",
    // The chat list, archive, search, read marks and quoted posts of the app.
    "crates/records/src/chat/archived.rs",
    "crates/records/src/chat/files.rs",
    // Explicit # references and paged rereads only, after session/source visibility checks.
    "crates/records/src/chat/mentions.rs",
    // Test-only shared-room visibility/edit/deletion fixtures for that reader.
    "crates/records/src/chat/mentions/tests.rs",
    // The title and day of events a caller was already allowed to read.
    "crates/records/src/chat/provenance.rs",
    "crates/records/src/chat/quote.rs",
    "crates/records/src/chat/search.rs",
    "crates/records/src/chat/tree.rs",
    "crates/records/src/chat/tree/latest.rs",
    "src/chat/read.rs",
    // What asks for the user, and alerts, which name nobody and quote nothing.
    "src/inbox/social.rs",
    "src/notifications/rooms.rs",
    // Copies the files of posts to those who have the posts.
    "src/people/files.rs",
    // The rooms as the app lists them.
    "src/people/heads.rs",
    // The chat of a room where the engine itself asks, and what it asks about.
    "src/people/questions.rs",
    // Numbers of what was read.
    "src/people/reads.rs",
];
/// These read the tables for what an own chat took back, copied or ended, by
/// kinds, turns or marks that no entry of a room has.
const RECORDS: &[&str] = &[
    "crates/ai/src/ai/compact.rs",
    "crates/ai/src/ai/ledger.rs",
    "crates/core/src/auth.rs",
    "crates/core/src/db/importer.rs",
    "crates/records/src/chat/branch.rs",
    "crates/records/src/chat/handoff.rs",
    // Effect fences on ai_started and waiting markers joined to narrow views.
    "crates/records/src/chat/recovery.rs",
    "crates/tools/src/ai/tools/images/tests/generated.rs",
    "crates/tools/src/ai/tools/schedule/device.rs",
    // Steering writes restart flags only, never reads event text.
    "src/chat.rs",
    "src/chat/delete.rs",
    "src/chat/fork.rs",
    // Recovery reads message text and attachments through croffle.events.
    "src/chat/restart.rs",
    "src/chat/rewind.rs",
    "src/chat/tree/organize.rs",
    "src/inbox.rs",
    // Writes and compares the copies of rooms, also of what was deleted.
    "src/people/log.rs",
    "src/tests/integrations/engine.rs",
];

fn sources(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("source directory") {
        let path = entry.expect("source entry").path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
}

/// The name in the manifest of the crate in `dir`.
fn package(dir: &Path) -> String {
    let manifest = std::fs::read_to_string(dir.join("Cargo.toml")).expect("a manifest");
    let name = manifest
        .lines()
        .find_map(|line| line.strip_prefix("name = "));
    name.expect("a package name").to_owned()
}

/// The names of all crates in the lock file that use the database.
fn with_database(lock: &str) -> Vec<String> {
    lock.split("[[package]]")
        .filter(|package| package.lines().any(|line| line == " \"sqlx\","))
        .filter_map(|package| {
            package
                .lines()
                .find_map(|line| line.strip_prefix("name = "))
        })
        .map(str::to_owned)
        .collect()
}

#[test]
fn only_known_files_name_what_holds_the_entries_of_rooms() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut crates = vec![root.to_owned()];
    for entry in std::fs::read_dir(root.join("crates")).expect("the layers") {
        crates.push(entry.expect("a layer").path());
    }
    // One elsewhere would read them unseen.
    let mut scanned: Vec<String> = crates.iter().map(|dir| package(dir)).collect();
    scanned.sort();
    let lock = std::fs::read_to_string(root.join("../Cargo.lock")).expect("the lock file");
    assert_eq!(with_database(&lock), scanned);

    let mut found = Vec::new();
    for dir in &crates {
        sources(&dir.join("src"), &mut found);
    }
    let naming = |names: [&str; 2]| {
        let mut files: Vec<String> = found
            .iter()
            .filter(|path| {
                let text = std::fs::read_to_string(path).expect("source text");
                names.iter().any(|name| text.contains(name))
            })
            .map(|path| {
                let path = path.strip_prefix(root).expect("below the engine");
                path.to_string_lossy().into_owned()
            })
            .collect();
        files.sort();
        files
    };
    assert_eq!(naming(["chat_events", "chat_sessions"]), WIDE);
    let records: Vec<String> = naming(["event_records", "session_records"])
        .into_iter()
        .filter(|file| !WIDE.contains(&file.as_str()))
        .collect();
    assert_eq!(records, RECORDS);
}
