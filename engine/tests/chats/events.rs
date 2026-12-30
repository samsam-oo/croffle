//! The shared event log: actor attribution, storage time, cursor order under
//! concurrent writers on separate engine instances, bounded replay,
//! validation including the credential guard, and append-only enforcement.

use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use croffle_engine::Fault;
use croffle_engine::auth::{Auth, Kind};
use croffle_engine::db;
use croffle_engine::db::PgPool;
use croffle_engine::events::{self, Events};
use croffle_proto::v1;

use crate::support::{self, TestDb};

const TIMEOUT: Duration = Duration::from_secs(15);
/// Last migration before events recorded when they were stored.
const BEFORE_EVENT_TIMES: i64 = 26;

async fn setup() -> (TestDb, PgPool) {
    let test_db = TestDb::migrated().await;
    let pool = test_db.pool().await;
    (test_db, pool)
}

async fn teardown(test_db: TestDb, pools: &[&PgPool]) {
    for pool in pools {
        pool.close().await;
    }
    test_db.drop_database().await;
}

/// Pairs a device; `n` picks a distinct documentation address so the
/// pairing limiter never interferes.
async fn device(pool: &PgPool, n: u8) -> i64 {
    let auth = Auth::new(pool.clone());
    let token = auth.issue(Kind::Device).await.expect("issue pairing token");
    auth.redeem(
        &token,
        Kind::Device,
        IpAddr::V4(Ipv4Addr::new(192, 0, 2, n)),
    )
    .await
    .expect("redeem pairing token")
    .id
}

fn user(text: impl Into<String>) -> v1::Event {
    v1::Event {
        kind: "user".to_owned(),
        bot_id: 1,
        session_id: 1,
        text: text.into(),
        ..Default::default()
    }
}

/// Every event after `after`, following pages the way a replaying client does.
async fn replay(events: &Events, mut after: i64) -> Vec<v1::Event> {
    let mut all = Vec::new();
    loop {
        let page = events.page(after).await.expect("page");
        let Some(last) = page.last() else {
            return all;
        };
        after = last.cursor;
        all.extend(page);
    }
}

fn sqlstate(result: Result<sqlx::postgres::PgQueryResult, sqlx::Error>) -> Option<String> {
    let err = result.expect_err("statement must be refused");
    err.as_database_error()?
        .code()
        .map(|code| code.into_owned())
}

#[tokio::test]
async fn appends_record_the_caller_and_every_reader_sees_one_stream() {
    let (test_db, pool) = setup().await;
    let first_device = device(&pool, 1).await;
    let second_device = device(&pool, 2).await;
    let events = Events::new(pool.clone());
    assert_eq!(events.latest().await, Ok(0));
    assert_eq!(events.page(0).await, Ok(Vec::new()));

    // A caller-supplied cursor, actor, and time are replaced, never stored:
    // the time is the database clock at the append, even when the claimed
    // one is out of range.
    let start = support::database_millis(&pool).await;
    let spoofed = v1::Event {
        cursor: 999,
        actor_id: second_device,
        created_at_ms: 1,
        ..user("hello")
    };
    let first = events.append(first_device, spoofed).await.expect("append");
    assert_eq!(first.actor_id, first_device);
    assert!(first.cursor > 0 && first.cursor != 999);
    assert_eq!(first.text, "hello");

    let reply = v1::Event {
        kind: "assistant".to_owned(),
        created_at_ms: i64::MAX,
        ..user("hi")
    };
    let second = events.append(second_device, reply).await.expect("append");
    let end = support::database_millis(&pool).await;
    assert!(second.cursor > first.cursor);
    assert_eq!(second.actor_id, second_device);
    for stored in [&first, &second] {
        assert!(
            (start..=end).contains(&stored.created_at_ms),
            "{start}..={end}: {stored:?}"
        );
    }

    // Another instance reads the identical stream from the database.
    let other = Events::new(pool.clone());
    assert_eq!(other.page(0).await, Ok(vec![first.clone(), second.clone()]));
    assert_eq!(other.page(first.cursor).await, Ok(vec![second.clone()]));
    assert_eq!(other.page(second.cursor).await, Ok(Vec::new()));
    assert_eq!(other.latest().await, Ok(second.cursor));

    teardown(test_db, &[&pool]).await;
}

#[tokio::test]
async fn replay_pages_are_bounded_and_ordered() {
    let (test_db, pool) = setup().await;
    let actor = device(&pool, 1).await;
    let events = Events::new(pool.clone());
    for i in 0..105 {
        events
            .append(actor, user(format!("message {i}")))
            .await
            .expect("append");
    }

    let page = events.page(0).await.expect("page");
    assert_eq!(page.len(), 100);
    assert!(page.windows(2).all(|pair| pair[0].cursor < pair[1].cursor));
    assert_eq!(page[0].text, "message 0");
    let rest = events.page(page[99].cursor).await.expect("page");
    assert_eq!(rest.len(), 5);
    assert_eq!(rest[4].text, "message 104");
    assert_eq!(events.latest().await, Ok(rest[4].cursor));
    assert_eq!(events.page(-1).await, Err(Fault::Invalid));

    teardown(test_db, &[&pool]).await;
}

#[tokio::test]
async fn invalid_events_are_rejected_before_storage() {
    let (test_db, pool) = setup().await;
    let actor = device(&pool, 1).await;
    let events = Events::new(pool.clone());

    let too_long = "k".repeat(65);
    let kinds: [&str; 5] = ["", "User", "user-x", "1user", &too_long];
    for kind in kinds {
        let event = v1::Event {
            kind: kind.to_owned(),
            ..user("x")
        };
        assert_eq!(events.append(actor, event).await, Err(Fault::Invalid));
    }
    let oversized = user("a".repeat(16 * 1024 + 1));
    assert_eq!(events.append(actor, oversized).await, Err(Fault::Invalid));
    let negative = v1::Event {
        bot_id: -1,
        ..user("x")
    };
    assert_eq!(events.append(actor, negative).await, Err(Fault::Invalid));
    let nameless = v1::Event {
        kind: "result".to_owned(),
        call_id: -1,
        ..user("x")
    };
    assert_eq!(events.append(actor, nameless).await, Err(Fault::Invalid));
    // Only a user's message and a gallery of the AI have images, at most 6,
    // and a gallery is never without.
    for (kind, image_count) in [
        ("user", 7),
        ("assistant", 1),
        ("assistant_images", 0),
        ("assistant_images", 7),
    ] {
        let event = v1::Event {
            kind: kind.to_owned(),
            image_count,
            ..user("x")
        };
        assert_eq!(events.append(actor, event).await, Err(Fault::Invalid));
    }
    // Only a user's message has files, at most 6 together with its images.
    for (kind, image_count, file_count) in [
        ("user", 0, 7),
        ("user", 3, 4),
        ("import_user", 0, 1),
        ("assistant_images", 1, 1),
    ] {
        let event = v1::Event {
            kind: kind.to_owned(),
            image_count,
            file_count,
            ..user("x")
        };
        assert_eq!(events.append(actor, event).await, Err(Fault::Invalid));
    }
    // Credential-shaped text never reaches the log, whatever the kind.
    let bearer = format!("Authorization: Bearer {}", "Ab1".repeat(8));
    for kind in ["user", "assistant", "ai_delta", "result", "channel"] {
        let event = v1::Event {
            kind: kind.to_owned(),
            ..user(bearer.clone())
        };
        assert_eq!(events.append(actor, event).await, Err(Fault::Invalid));
    }
    assert_eq!(events.append(0, user("x")).await, Err(Fault::Invalid));
    // The actor must be a paired device.
    assert!(events.append(actor + 1000, user("x")).await.is_err());
    assert_eq!(events.latest().await, Ok(0));

    // Boundary values and extensible kinds are accepted.
    let widest = v1::Event {
        kind: "k".repeat(64),
        ..user("a".repeat(16 * 1024))
    };
    events.append(actor, widest).await.expect("append widest");
    let bare = v1::Event {
        kind: "node_status_2".to_owned(),
        ..Default::default()
    };
    events.append(actor, bare).await.expect("append bare");
    assert_eq!(events.page(0).await.expect("page").len(), 2);

    teardown(test_db, &[&pool]).await;
}

#[tokio::test]
async fn stored_events_cannot_be_changed_or_removed() {
    let (test_db, pool) = setup().await;
    let actor = device(&pool, 1).await;
    let events = Events::new(pool.clone());
    let stored = events.append(actor, user("keep")).await.expect("append");

    // Under both names: the table, and the view of what shows in it.
    for (statement, refused) in [
        ("UPDATE croffle.events SET text = 'changed'", "42501"),
        ("UPDATE croffle.events SET created_at_ms = 0", "42501"),
        ("UPDATE croffle.events SET origin = 0", "42501"),
        ("DELETE FROM croffle.events", "42501"),
        ("DELETE FROM croffle.events WHERE false", "42501"),
        ("UPDATE croffle.event_records SET text = 'changed'", "42501"),
        (
            "UPDATE croffle.event_records SET created_at_ms = 0",
            "42501",
        ),
        ("UPDATE croffle.event_records SET origin = 0", "42501"),
        ("DELETE FROM croffle.event_records", "42501"),
        ("DELETE FROM croffle.event_records WHERE false", "42501"),
        // Referenced by channel_messages.event_cursor, so a plain TRUNCATE
        // fails on the foreign key first; CASCADE reaches the trigger.
        ("TRUNCATE croffle.event_records", "0A000"),
        ("TRUNCATE croffle.event_records CASCADE", "42501"),
    ] {
        assert_eq!(
            sqlstate(sqlx::query(statement).execute(&pool).await).as_deref(),
            Some(refused),
            "{statement}"
        );
    }
    // Cursors come only from the log's own sequence.
    let explicit = sqlx::query(
        "INSERT INTO croffle.events (cursor, actor_id, kind, bot_id, session_id, approval_id, text) \
         VALUES (1000, $1, 'user', 0, 0, 0, 'forged')",
    )
    .bind(actor)
    .execute(&pool)
    .await;
    assert_eq!(sqlstate(explicit), Some("428C9".to_owned()));
    // Even a direct insert cannot store a time outside the wire range.
    for time in [-1, 8_640_000_000_000_001_i64] {
        let outside = sqlx::query(
            "INSERT INTO croffle.events \
             (actor_id, kind, bot_id, session_id, approval_id, text, created_at_ms) \
             VALUES ($1, 'user', 0, 0, 0, 'forged', $2)",
        )
        .bind(actor)
        .bind(time)
        .execute(&pool)
        .await;
        assert_eq!(sqlstate(outside), Some("23514".to_owned()), "{time}");
    }

    assert_eq!(events.page(0).await, Ok(vec![stored]));
    teardown(test_db, &[&pool]).await;
}

/// Events stored before the log kept times stay unknown (0) after the
/// upgrade; events appended after it carry the database clock.
#[tokio::test]
async fn events_from_before_the_upgrade_have_an_unknown_time() {
    let test_db = TestDb::create().await;
    let pool = test_db.pool().await;
    db::migrator()
        .run_to(BEFORE_EVENT_TIMES, pool.raw())
        .await
        .expect("migrate to before event times");
    let actor: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.devices (kind, key_hash) VALUES ('device', $1) RETURNING id",
    )
    .bind(vec![1_u8; 32])
    .fetch_one(&pool)
    .await
    .expect("insert a legacy device");
    let legacy: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.events (actor_id, kind, bot_id, session_id, approval_id, text) \
         VALUES ($1, 'user', 1, 1, 0, 'before') RETURNING cursor",
    )
    .bind(actor)
    .fetch_one(&pool)
    .await
    .expect("insert a legacy event");
    db::migrate(&pool).await.expect("upgrade the database");

    let events = Events::new(pool.clone());
    let start = support::database_millis(&pool).await;
    let fresh = events.append(actor, user("after")).await.expect("append");
    let end = support::database_millis(&pool).await;
    let replayed = replay(&events, 0).await;
    assert_eq!(
        replayed
            .iter()
            .map(|event| (event.cursor, event.text.as_str()))
            .collect::<Vec<_>>(),
        [(legacy, "before"), (fresh.cursor, "after")]
    );
    assert_eq!(replayed[0].created_at_ms, 0, "{:?}", replayed[0]);
    assert_eq!(replayed[1], fresh);
    assert!(
        (start..=end).contains(&fresh.created_at_ms),
        "{start}..={end}: {fresh:?}"
    );

    teardown(test_db, &[&pool]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn concurrent_writers_on_two_instances_commit_in_cursor_order() {
    const WRITERS: usize = 8;
    const PER_WRITER: usize = 25;
    let total = WRITERS * PER_WRITER;

    let (test_db, pool) = setup().await;
    let second_pool = test_db.pool().await;
    let actor = device(&pool, 1).await;
    let instances = [Events::new(pool.clone()), Events::new(second_pool.clone())];

    // A live reader that only ever pages after the last cursor it saw. If a
    // smaller cursor could commit after a larger one, it would be skipped
    // and the reader would never reach `total`.
    let reader = {
        let events = instances[0].clone();
        tokio::spawn(async move {
            let mut seen = Vec::with_capacity(total);
            let mut after = 0;
            while seen.len() < total {
                let page = events.page(after).await.expect("page");
                match page.last() {
                    Some(last) => after = last.cursor,
                    None => tokio::time::sleep(Duration::from_millis(1)).await,
                }
                seen.extend(page);
            }
            seen
        })
    };

    let writers: Vec<_> = (0..WRITERS)
        .map(|writer| {
            let events = instances[writer % 2].clone();
            tokio::spawn(async move {
                for i in 0..PER_WRITER {
                    events
                        .append(actor, user(format!("{writer}:{i}")))
                        .await
                        .expect("append");
                }
            })
        })
        .collect();
    for writer in writers {
        tokio::time::timeout(TIMEOUT, writer)
            .await
            .expect("writer finishes")
            .expect("writer task");
    }
    let seen = tokio::time::timeout(TIMEOUT, reader)
        .await
        .expect("live reader sees every event")
        .expect("reader task");

    let stored = replay(&instances[1], 0).await;
    assert_eq!(seen, stored);
    assert_eq!(stored.len(), total);
    assert!(
        stored
            .windows(2)
            .all(|pair| pair[0].cursor < pair[1].cursor)
    );
    // Each writer's own appends keep their order.
    for writer in 0..WRITERS {
        let prefix = format!("{writer}:");
        let order: Vec<usize> = stored
            .iter()
            .filter_map(|event| event.text.strip_prefix(&prefix)?.parse().ok())
            .collect();
        assert_eq!(order, (0..PER_WRITER).collect::<Vec<_>>());
    }

    teardown(test_db, &[&pool, &second_pool]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_writer_holds_the_log_until_its_transaction_ends() {
    let (test_db, pool) = setup().await;
    let second_pool = test_db.pool().await;
    let first_device = device(&pool, 1).await;
    let second_device = device(&pool, 2).await;
    let events = Events::new(pool.clone());
    let elsewhere = Events::new(second_pool.clone());

    let mut tx = pool.begin().await.expect("begin");
    let held = events::append_in(&mut tx, first_device, user("held"))
        .await
        .expect("append in transaction");
    assert_eq!(held.actor_id, first_device);

    // A writer on another instance waits for the lock, and nothing is
    // visible before the commit.
    let waiting = {
        let elsewhere = elsewhere.clone();
        tokio::spawn(async move { elsewhere.append(second_device, user("waiting")).await })
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!waiting.is_finished());
    assert_eq!(elsewhere.latest().await, Ok(0));

    tx.commit().await.expect("commit");
    let after = tokio::time::timeout(TIMEOUT, waiting)
        .await
        .expect("waiting writer proceeds")
        .expect("writer task")
        .expect("append");
    assert!(after.cursor > held.cursor);
    assert_eq!(
        elsewhere.page(0).await,
        Ok(vec![held.clone(), after.clone()])
    );

    // A rolled-back append leaves no event; later cursors may skip its slot.
    let mut tx = pool.begin().await.expect("begin");
    events::append_in(&mut tx, first_device, user("discarded"))
        .await
        .expect("append in transaction");
    tx.rollback().await.expect("rollback");
    let last = events
        .append(first_device, user("last"))
        .await
        .expect("append");
    assert!(last.cursor > after.cursor);
    assert_eq!(elsewhere.page(after.cursor).await, Ok(vec![last]));

    teardown(test_db, &[&pool, &second_pool]).await;
}

#[tokio::test]
async fn subscribers_wake_after_commit_without_data() {
    let (test_db, pool) = setup().await;
    let actor = device(&pool, 1).await;
    let events = Events::new(pool.clone());
    let mut wake = events.clone().subscribe();

    events.append(actor, user("one")).await.expect("append");
    tokio::time::timeout(TIMEOUT, wake.recv())
        .await
        .expect("woken")
        .expect("wake signal");

    // `append_in` leaves the wake to the caller, after its commit.
    let mut tx = pool.begin().await.expect("begin");
    events::append_in(&mut tx, actor, user("two"))
        .await
        .expect("append in transaction");
    tx.commit().await.expect("commit");
    assert!(wake.try_recv().is_err());
    events.notify();
    assert_eq!(wake.try_recv(), Ok(()));

    teardown(test_db, &[&pool]).await;
}
