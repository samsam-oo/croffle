//! Chats that were long before their latest messages were kept apart, and the
//! way back that the README gives operators.

use croffle_engine::db;
use croffle_engine::http::AppState;
use croffle_engine::people::{self, log};
use sqlx::AssertSqlSafe;

use super::super::answers::worker_on;
use super::super::room_log::rooms_in_log;
use super::*;
use crate::support::TestDb;
use crate::support::domain::Client;

/// Messages of a [`talk`].
pub(in crate::accounts::social) const TALK: usize = 1000;

/// A long talk by `author` at the end of `room`, the same on every server.
pub(in crate::accounts::social) async fn talk(pool: &PgPool, room: &Value, author: &Device) {
    sqlx::query(
        "UPDATE croffle.local_rooms SET timeline = jsonb_set(timeline, '{messages}', \
             (timeline->'messages') || (SELECT jsonb_agg(jsonb_build_object( \
                 'id', md5(id || n), 'author', $2::text, 'kind', 'message', \
                 'target', NULL, 'reply_to', NULL, 'text', 'Talk ' || n, 'via_bot', false, \
                 'sent_at', 1700000000000 + n) ORDER BY n) FROM generate_series(1, $3) n)) \
         WHERE id = $1",
    )
    .bind(room.as_str())
    .bind(&author.user)
    .bind(TALK as i32)
    .execute(pool)
    .await
    .expect("a long talk");
}

/// Runs exactly what the README tells operators to run.
pub(in crate::accounts::social) async fn rejoin_messages(db: &TestDb) {
    let readme = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../README.md"));
    let readme = readme.expect("README.md");
    let (_, section) = readme
        .split_once("### Rejoin long friend and group chats\n")
        .expect("the section");
    let (_, sql) = section.split_once("<<'SQL'\n").expect("the statements");
    let (sql, _) = sql.split_once("\nSQL\n").expect("their end");
    let admin = db.pool().await;
    sqlx::raw_sql(AssertSqlSafe(sql.to_owned()))
        .execute(admin.raw())
        .await
        .expect("join the messages");
    admin.close().await;
}

/// How many messages of `room` the engine itself keeps apart.
pub(in crate::accounts::social) async fn parted(pool: &PgPool, room: &Value) -> i32 {
    sqlx::query_scalar("SELECT past_count FROM croffle.local_rooms WHERE id = $1")
        .bind(room.as_str())
        .fetch_one(pool)
        .await
        .expect("the room")
}

async fn tables(pool: &sqlx::PgPool) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT tablename::text FROM pg_tables WHERE schemaname = 'croffle' ORDER BY 1",
    )
    .fetch_all(pool)
    .await
    .expect("tables")
}

/// Every row of every table, with each room whole.
async fn everything(db: &TestDb) -> Vec<(String, Value)> {
    let admin = db.pool().await;
    let mut all = Vec::new();
    for table in tables(admin.raw()).await {
        let row = if matches!(table.as_str(), "local_rooms" | "people_rooms") {
            "to_jsonb(t) - 'past' - 'past_count' || jsonb_build_object( \
                 'timeline', croffle.room_document(t.timeline, t.past))"
        } else {
            "to_jsonb(t)"
        };
        let rows = sqlx::query_scalar(AssertSqlSafe(format!(
            "SELECT coalesce(jsonb_agg(v ORDER BY v::text), '[]') \
             FROM (SELECT {row} AS v FROM croffle.{table} t) r"
        )));
        all.push((table, rows.fetch_one(admin.raw()).await.expect("rows")));
    }
    admin.close().await;
    all
}

/// The data of `db` in a database of the version before long chats had two
/// parts.
async fn older(db: TestDb) -> TestDb {
    let old = TestDb::create().await;
    let (from, to) = (db.pool().await, old.pool().await);
    let migrator = db::migrator();
    let before = migrator
        .iter()
        .take_while(|migration| migration.description != "room history")
        .last()
        .expect("a version before it")
        .version;
    migrator.run_to(before, to.raw()).await.expect("migrate");
    let names = tables(to.raw()).await;
    // Nothing runs because of the copying, and the order does not matter.
    let mut copy = to.raw().begin().await.expect("transaction");
    let list = names.iter().map(|name| format!("croffle.{name}"));
    let list = list.collect::<Vec<_>>().join(", ");
    sqlx::raw_sql(AssertSqlSafe(format!(
        "SET LOCAL session_replication_role = replica; TRUNCATE {list}"
    )))
    .execute(&mut *copy)
    .await
    .expect("an empty database");
    for name in names {
        // As text, which every type has and takes back.
        let (columns, texts, values): (String, String, String) = sqlx::query_as(
            "SELECT string_agg(format('%I', attname), ', '), \
                 string_agg(format('%L, %I::text', attname, attname), ', '), \
                 string_agg(format('(r->>%L)::%s', attname, format_type(atttypid, atttypmod)), ', ') \
             FROM pg_attribute \
             WHERE attrelid = ('croffle.' || $1)::regclass AND attnum > 0 \
                 AND NOT attisdropped AND attgenerated = ''",
        )
        .bind(&name)
        .fetch_one(&mut *copy)
        .await
        .expect("columns");
        let rows: Value = sqlx::query_scalar(AssertSqlSafe(format!(
            "SELECT coalesce(jsonb_agg(jsonb_object(ARRAY[{texts}])), '[]') FROM croffle.{name}"
        )))
        .fetch_one(from.raw())
        .await
        .expect("rows");
        sqlx::query(AssertSqlSafe(format!(
            "INSERT INTO croffle.{name} ({columns}) OVERRIDING SYSTEM VALUE \
             SELECT {values} FROM jsonb_array_elements($1) r"
        )))
        .bind(rows)
        .execute(&mut *copy)
        .await
        .unwrap_or_else(|error| panic!("{name}: {error}"));
    }
    let sequences: Vec<(String, i64)> = sqlx::query_as(
        "SELECT sequencename::text, last_value FROM pg_sequences \
         WHERE schemaname = 'croffle' AND last_value IS NOT NULL",
    )
    .fetch_all(from.raw())
    .await
    .expect("numbers");
    for (name, last) in sequences {
        sqlx::query("SELECT setval(('croffle.' || quote_ident($1))::regclass, $2)")
            .bind(name)
            .bind(last)
            .execute(&mut *copy)
            .await
            .expect("go on from there");
    }
    copy.commit().await.expect("the copy");
    from.close().await;
    to.close().await;
    db.drop_database().await;
    old
}

/// The rooms of [`history`].
struct Rooms {
    open: Value,
    closed: Value,
    /// The first message of the open one.
    first: Value,
}

/// A long group with an answer, a quote and someone who left, and a long chat
/// that is over. Everyone has read both.
async fn history(harness: &Harness, state: &AppState, trio: [&Device; 3]) -> Rooms {
    let [alice, bob, carol] = trio;
    let [guide] = bots(alice, ["Guide"]).await;
    for friend in [bob, carol] {
        alice.post(SOCIAL, &grant(friend, &[&guide])).await;
    }
    let chat = json!({"op":"chat", "fresh":true, "title":"Trip", "bot_id":guide, "members":[
        {"user":bob.user, "bot_id":null}, {"user":carol.user, "bot_id":null}]});
    let open = alice.post(SOCIAL, &chat).await["room"].clone();
    let ask = send(&open, Some(alice), "Which way?", false);
    bob.post(PEOPLE, &ask).await;
    people::tick(state).await.expect("Guide answers");
    talk(&harness.pool, &open, bob).await;
    let first = post_id(bob, &open, 0).await;
    let mut quoting = send(&open, None, "@owner about that", false);
    quoting["quote"] = first.clone();
    carol.post(PEOPLE, &quoting).await;
    carol.post(PEOPLE, &close(&open)).await;
    bob.post(PEOPLE, &send(&open, None, "Without her", false))
        .await;

    let mut chat = dm(bob);
    chat["fresh"] = json!(true);
    let closed = alice.post(SOCIAL, &chat).await["room"].clone();
    talk(&harness.pool, &closed, alice).await;
    bob.post(PEOPLE, &close(&closed)).await;
    for person in trio {
        person.get(PEOPLE).await;
    }
    assert_eq!(log::settle(state).await, Ok(true));
    Rooms {
        open,
        closed,
        first,
    }
}

/// Ends the engine and leaves its database.
async fn stop(harness: Harness, state: AppState) -> TestDb {
    harness.server.stop().await;
    drop(state);
    harness.pool.close().await;
    harness.db
}

fn count(view: &Value, id: &Value) -> usize {
    room(view, id)["messages"]
        .as_array()
        .expect("messages")
        .len()
}

#[tokio::test(flavor = "multi_thread")]
async fn chats_that_were_long_before_the_upgrade_are_split_without_a_loss() {
    let (harness, _fakes, state) = answers::with_worker().await;
    let (mut alice, mut bob, mut carol) = trio(&harness).await;
    let Rooms {
        open,
        closed,
        first,
    } = history(&harness, &state, [&alice, &bob, &carol]).await;
    let (open, closed) = (&open, &closed);
    let mut before = Vec::new();
    for person in [&alice, &bob, &carol] {
        before.push(person.get(PEOPLE).await);
    }
    let alerts = alice.get("/api/inbox").await["items"].clone();
    let db = stop(harness, state).await;
    rejoin_messages(&db).await;
    let db = older(db).await;
    let admin = db.pool().await;
    db::migrate(&admin).await.expect("upgrade");
    let whole: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM croffle.local_rooms WHERE past_count = 0 \
                     AND jsonb_array_length(timeline->'messages') >= $1), \
                (SELECT count(*) FROM croffle.people_rooms WHERE past_count = 0 \
                     AND jsonb_array_length(timeline->'messages') >= $1)",
    )
    .bind(TALK as i32)
    .fetch_one(&admin)
    .await
    .expect("rooms");
    assert_eq!(whole, (2, 5), "the upgrade itself touches no chat");

    // The engine takes the first post and dies before anyone gets it.
    sqlx::query(
        "UPDATE croffle.local_rooms SET timeline = jsonb_set(timeline, '{messages}', \
             (timeline->'messages') || jsonb_build_object('id', repeat('e', 32), \
                 'author', $2::text, 'kind', 'message', 'target', NULL, 'reply_to', NULL, \
                 'text', '@owner still there?', 'via_bot', false)) WHERE id = $1",
    )
    .bind(open.as_str())
    .bind(&bob.user)
    .execute(&admin)
    .await
    .expect("one more post");
    admin.close().await;

    let (harness, _fakes, state) = worker_on(db).await;
    for person in [&mut alice, &mut bob, &mut carol] {
        person.addr = harness.addr();
    }
    assert!(parted(&harness.pool, open).await > 900);
    let bobs = harness.pool.workspace(&bob.user);
    assert_eq!(past(&harness.pool, open).await, 0);
    let mut now = alice.get(PEOPLE).await;
    assert!(past(&harness.pool, open).await > 900);
    assert_eq!(past(&bobs, open).await, 0, "his copy is still as it was");
    let old = room(&before[0], open)["messages"].as_array().expect("old");
    let new = room(&now, open)["messages"].as_array().expect("new");
    assert_eq!(new[..old.len()], old[..]);
    assert_eq!(new.len(), old.len() + 1);
    assert_eq!(copy(&now, open)["quotes"], copy(&before[0], open)["quotes"]);
    let inbox = alice.get("/api/inbox").await;
    assert!(inbox.to_string().contains("still there?"), "{inbox}");

    // The rest arrives when the engine goes on, and only once.
    people::tick(&state).await.expect("a pass");
    let bobs_view = bob.get(PEOPLE).await;
    assert!(past(&bobs, open).await > 900);
    assert_eq!(
        room(&bobs_view, open)["messages"],
        room(&now, open)["messages"]
    );
    assert_eq!(alice.get(PEOPLE).await, now);
    assert_eq!(alice.get("/api/inbox").await["items"], inbox["items"]);
    let kinds = |items: &Value| items.as_array().expect("items").len();
    assert!(kinds(&inbox["items"]) <= kinds(&alerts) + 1);
    assert_eq!(log::settle(&state).await, Ok(true));

    // What was over stays as it was.
    let carols = carol.get(PEOPLE).await;
    assert_eq!(copy(&carols, open), copy(&before[2], open));
    for (view, before) in [(&now, &before[0]), (&bobs_view, &before[1])] {
        assert_eq!(copy(view, closed), copy(before, closed));
        assert_eq!(room(view, closed)["status"], "closed");
    }

    // Everything of before can still be answered, changed and shown.
    let mut quoting = send(open, None, "Still about that", false);
    quoting["quote"] = first.clone();
    alice.post(PEOPLE, &quoting).await;
    bob.post(PEOPLE, &react(open, &first, "👍", true)).await;
    let known = [seat(&alice, &[]), seat(&bob, &[])];
    let rosters = alice
        .post(SOCIAL, &json!({"op":"roster", "room":open}))
        .await;
    let guide = rosters["members"]
        .as_array()
        .expect("roster")
        .iter()
        .find(|member| member["user"] == alice.user)
        .expect("alice")["bot_ids"][0]
        .clone();
    let with = |people: &[Value]| {
        let mut people = people.to_vec();
        people[0]["bot_ids"] = json!([guide]);
        people
    };
    let mut back = known.to_vec();
    back.push(seat(&carol, &[]));
    alice
        .post(SOCIAL, &expand(open, &with(&known), &with(&back)))
        .await;
    now = carol.get(PEOPLE).await;
    assert_eq!(count(&now, open), old.len() + 3);
    assert_eq!(room(&now, open)["status"], "active");

    // And without the log, for pages that know it too.
    assert!(rooms_in_log(&harness, "off").await.0);
    for person in [&alice, &bob, &carol] {
        assert_eq!(count(&person.get(PEOPLE).await, open), old.len() + 3);
        let client = Client::open(person.addr, &person.key, &[]).await;
        let mut page = client.expect("page").with_rooms().await;
        let answer = page.request("GET", PEOPLE, &json!({"log":true})).await;
        assert_eq!(count(&parsed(answer, 200), open), old.len() + 3);
    }
    let (on, said) = rooms_in_log(&harness, "on").await;
    assert!(on, "{said}");
    drop(state);
    finish(harness).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_operator_joins_long_chats_again_and_nobody_hears_of_it() {
    let (harness, _fakes, state) = answers::with_worker().await;
    let (mut alice, mut bob, mut carol) = trio(&harness).await;
    let Rooms { open, closed, .. } = history(&harness, &state, [&alice, &bob, &carol]).await;
    let mut before = Vec::new();
    for person in [&alice, &bob, &carol] {
        before.push((
            person.get(PEOPLE).await,
            person.get("/api/inbox").await["items"].clone(),
        ));
    }
    assert!(parted(&harness.pool, &open).await > 900);
    assert!(past(&harness.pool, &open).await > 900);
    let db = stop(harness, state).await;
    let rows = everything(&db).await;
    rejoin_messages(&db).await;
    for ((table, after), (_, before)) in everything(&db).await.iter().zip(&rows) {
        assert!(after == before, "{table} changed");
    }
    let admin = db.pool().await;
    let left: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM croffle.local_rooms \
                     WHERE past <> '[]' OR past_count <> 0 \
                         OR jsonb_array_length(timeline->'messages') <> last_seq), \
                (SELECT count(*) FROM croffle.people_rooms \
                     WHERE past <> '[]' OR past_count <> 0 \
                         OR jsonb_array_length(timeline->'messages') <> cardinality(sent_at)), \
                (SELECT count(*) FROM pg_trigger WHERE tgenabled <> 'O' AND tgrelid IN \
                     ('croffle.local_rooms'::regclass, 'croffle.people_rooms'::regclass))",
    )
    .fetch_one(&admin)
    .await
    .expect("rooms");
    assert_eq!(left, (0, 0, 0), "all whole, and the triggers are back");
    admin.close().await;

    let (harness, _fakes, state) = worker_on(db).await;
    for person in [&mut alice, &mut bob, &mut carol] {
        person.addr = harness.addr();
    }
    people::tick(&state).await.expect("a pass");
    for (person, (view, inbox)) in [&alice, &bob, &carol].into_iter().zip(&before) {
        assert_eq!(person.get(PEOPLE).await, *view);
        assert_eq!(person.get("/api/inbox").await["items"], *inbox);
    }
    assert_eq!(log::settle(&state).await, Ok(true));
    assert_eq!(parted(&harness.pool, &open).await, 0);
    // The next message splits only its own chat.
    bob.post(PEOPLE, &send(&open, None, "Goes on", false)).await;
    let view = alice.get(PEOPLE).await;
    assert_eq!(count(&view, &open), count(&before[0].0, &open) + 1);
    assert!(parted(&harness.pool, &open).await > 900);
    assert_eq!(parted(&harness.pool, &closed).await, 0);
    drop(state);
    finish(harness).await;
}
