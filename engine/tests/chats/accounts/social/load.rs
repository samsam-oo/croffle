//! How long posts of a busy group chat take to appear, and how long everyone
//! else waits for the lock of the log meanwhile. It measures and prints, so it
//! only runs when asked for. It is what `MAX_MEMBERS`
//! (engine/src/people/policy.rs) has to be checked with:
//!
//! ```text
//! ROOM_LOAD_PEOPLE=16 ROOM_LOAD_HISTORY=10000 cargo test --locked \
//!     -p croffle-engine --test chats room_load -- --ignored --nocapture
//! ```

use std::sync::Arc;
use std::time::{Duration, Instant};

use croffle_engine::people::log;
use croffle_proto::v1::envelope::Payload;
use tokio::sync::mpsc;

use super::rejoin::crowd;
use super::*;
use crate::support::log::Client;

/// `WRITE_LOCK` of engine/src/events.rs.
const LOG_LOCK: i64 = i64::from_be_bytes(*b"croflevt");

fn setting(name: &str, default: usize) -> usize {
    std::env::var(name).map_or(default, |value| value.parse().expect(name))
}

fn report(what: &str, times: &mut [Duration]) {
    times.sort_unstable();
    let at = |part: usize| times[(times.len() * part / 100).min(times.len() - 1)].as_millis();
    println!(
        "{what}: p50 {} ms, p95 {} ms, p99 {} ms, most {} ms ({} times)",
        at(50),
        at(95),
        at(99),
        at(100),
        times.len()
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement, run by itself"]
async fn room_load() {
    let people = setting("ROOM_LOAD_PEOPLE", 8);
    let history = setting("ROOM_LOAD_HISTORY", 1000);
    let rate = setting("ROOM_LOAD_RATE", 20);
    let posts = rate * setting("ROOM_LOAD_SECONDS", 10);
    let (harness, _fakes, state) = answers::with_worker().await;
    let crowd = Arc::new(crowd(&harness, people).await);
    let owner = &crowd[0];
    let members: Vec<Value> = crowd[1..]
        .iter()
        .map(|person| json!({"user":person.user, "bot_id":null}))
        .collect();
    let chat = json!({"op":"chat", "fresh":true, "title":"Busy", "bot_id":null, "members":members});
    let room = owner.post(SOCIAL, &chat).await["room"].clone();
    sqlx::query(
        "UPDATE croffle.local_rooms SET timeline = jsonb_set(timeline, '{messages}', ( \
             SELECT coalesce(jsonb_agg(jsonb_build_object('id', lpad(to_hex(n), 32, '0'), \
                 'author', $2::text, 'kind', 'message', 'target', NULL, 'reply_to', NULL, \
                 'text', 'Earlier message ' || n || repeat(' and so on', 8), 'via_bot', false, \
                 'sent_at', 1700000000000 + n) ORDER BY n), '[]') \
             FROM generate_series(1, $3) n)) WHERE id = $1",
    )
    .bind(room.as_str())
    .bind(&owner.user)
    .bind(i32::try_from(history).expect("history"))
    .execute(&harness.pool)
    .await
    .expect("history");
    for person in crowd.iter() {
        person.get(PEOPLE).await;
    }
    assert_eq!(log::settle(&state).await, Ok(true));

    if let Ok(path) = std::env::var("ROOM_LOAD_PROFILE") {
        let file = std::fs::File::create(path).expect("profile");
        tracing_subscriber::fmt()
            .json()
            .with_max_level(tracing::Level::DEBUG)
            .with_writer(std::sync::Mutex::new(file))
            .try_init()
            .expect("the only subscriber");
    }
    let (seen, mut arrivals) = mpsc::unbounded_channel();
    let mut pages = Vec::new();
    for person in crowd.iter() {
        let page = Client::open(person.addr).await.with_rooms();
        let (mut page, ..) = page.authenticated(&person.key, 0).await;
        let seen = seen.clone();
        pages.push(tokio::spawn(async move {
            loop {
                let Payload::Event(event) = page.next().await else {
                    continue;
                };
                if let Some(n) = event.text.strip_prefix("Load ") {
                    let n: usize = n.parse().expect("number");
                    seen.send((n, Instant::now())).expect("open");
                }
            }
        }));
    }
    drop(seen);
    // Connections of its own, as those of another account's work would be.
    let others = harness.db.pool().await;
    let waits = tokio::spawn({
        let others = others.clone();
        async move {
            let mut waits = Vec::new();
            let mut tick = tokio::time::interval(Duration::from_millis(25));
            let end = Instant::now() + Duration::from_secs((posts / rate) as u64);
            while Instant::now() < end {
                tick.tick().await;
                let mut tx = others.begin().await.expect("transaction");
                let started = Instant::now();
                sqlx::query("SELECT pg_advisory_xact_lock($1)")
                    .bind(LOG_LOCK)
                    .execute(&mut *tx)
                    .await
                    .expect("lock");
                waits.push(started.elapsed());
                tx.rollback().await.expect("release");
            }
            waits
        }
    });
    let mut tick =
        tokio::time::interval(Duration::from_secs(1) / u32::try_from(rate).expect("rate"));
    let mut sent = Vec::with_capacity(posts);
    let mut sending = Vec::with_capacity(posts);
    for n in 0..posts {
        tick.tick().await;
        sent.push(Instant::now());
        let (crowd, room) = (Arc::clone(&crowd), room.clone());
        sending.push(tokio::spawn(async move {
            let started = Instant::now();
            let post = send(&room, None, &format!("Load {n}"), false);
            let answer = crowd[n % crowd.len()].write(PEOPLE, &post).await;
            (answer, started.elapsed())
        }));
    }
    let mut accepted = Vec::with_capacity(posts);
    let mut refused = Vec::new();
    for (n, post) in sending.into_iter().enumerate() {
        let (answer, elapsed) = post.await.expect("post");
        if answer.status == 200 {
            accepted.push(elapsed);
        } else {
            refused.push((n, answer.status, answer.body, elapsed));
        }
    }
    let expected = accepted.len() * people;
    let mut shown = Vec::with_capacity(expected);
    let end = Instant::now() + Duration::from_secs(60);
    while shown.len() < expected
        && let Ok(Some((n, at))) = tokio::time::timeout_at(end.into(), arrivals.recv()).await
    {
        shown.push(at.duration_since(sent[n]));
    }
    for page in pages {
        page.abort();
    }
    let stored: Vec<String> = sqlx::query_scalar(
        "SELECT e.text FROM croffle.event_records e JOIN croffle.session_records s \
             ON s.id = e.session_id WHERE s.room = $1 AND s.ordering AND e.text LIKE 'Load %'",
    )
    .bind(room.as_str())
    .fetch_all(&harness.pool)
    .await
    .expect("the ordered log");
    assert_eq!(stored.len(), accepted.len(), "refused: {refused:?}");
    assert_eq!(shown.len(), expected, "everyone got every post");
    println!(
        "{people} people, {history} earlier posts, {posts} posts at {rate} a second, {} refused",
        refused.len()
    );
    for post in refused {
        println!("refused: {post:?}");
    }
    report("accepted", &mut accepted);
    report("shown to each person", &mut shown);
    report(
        "wait of others for the log",
        &mut waits.await.expect("waits"),
    );
    others.close().await;
    drop(state);
    finish(harness).await;
}
