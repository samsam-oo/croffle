use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use tokio::sync::oneshot::{self, Receiver};

use super::*;
use crate::testing::Database;

type Answer = Result<Bytes, Fault>;

/// A read that counts its start and ends with what `answer` gets.
fn read(
    started: &Arc<AtomicU32>,
    answer: Receiver<Answer>,
) -> impl Future<Output = Answer> + Send + 'static {
    let started = Arc::clone(started);
    async move {
        started.fetch_add(1, Ordering::Relaxed);
        answer.await.expect("answer")
    }
}

#[tokio::test]
async fn a_running_read_is_shared_and_its_result_is_not_kept() {
    let (loads, started) = (Loads::default(), Arc::new(AtomicU32::new(0)));
    let (end, answer) = oneshot::channel();
    let mut first = loads.join([1; 32], read(&started, answer));
    assert!((&mut first).now_or_never().is_none());

    let second = loads.join([1; 32], read(&started, oneshot::channel().1));
    let (other_end, answer) = oneshot::channel();
    other_end.send(Ok(Bytes::from("other"))).expect("send");
    let other = loads.join([2; 32], read(&started, answer));
    assert_eq!(other.await, Ok(Bytes::from("other")));

    // The one that started the read goes away; the other still gets it.
    drop(first);
    end.send(Err(Fault::Unavailable)).expect("still read");
    assert_eq!(second.clone().await, Err(Fault::Unavailable));
    assert_eq!(started.load(Ordering::Relaxed), 2);

    // `second` still holds the fault, but nobody else gets it.
    let (end, answer) = oneshot::channel();
    end.send(Ok(Bytes::from("new"))).expect("send");
    let later = loads.join([1; 32], read(&started, answer));
    assert_eq!(later.await, Ok(Bytes::from("new")));
    drop(second);
}

#[tokio::test]
async fn the_database_ends_a_read_over_its_limit() {
    let database = Database::create().await;
    let state = AppState::new(database.pool.clone());
    let mut blocker = database.pool.begin().await.expect("begin");
    sqlx::query("LOCK TABLE croffle.event_records")
        .execute(&mut *blocker)
        .await
        .expect("lock the events");

    let read = chats::items(&state, Language::En);
    let read = tokio::time::timeout(Duration::from_secs(10), read)
        .await
        .expect("the database ends it");
    assert_eq!(read.err(), Some(Fault::Unavailable));
    let waiting: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_stat_activity \
         WHERE datname = current_database() AND wait_event_type = 'Lock'",
    )
    .fetch_one(&mut *blocker)
    .await
    .expect("count what still waits");
    assert_eq!(waiting, 0);

    blocker.rollback().await.expect("unlock");
    assert!(chats::items(&state, Language::En).await.is_ok());
    drop(state);
    database.drop().await;
}
