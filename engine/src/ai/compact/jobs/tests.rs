use std::future::pending;

use super::*;

#[test]
fn claude_uses_the_measured_window_even_below_one_hundred_thousand() {
    let wait = |used, window| delay(Provider::Claude, used, window).map(|time| time.as_secs());
    assert_eq!(wait(99_999, None), None);
    assert_eq!(wait(100_000, None), Some(180));
    assert_eq!(wait(15_999, Some(32_000)), None);
    assert_eq!(wait(16_000, Some(32_000)), Some(180));
    assert_eq!(wait(22_400, Some(32_000)), Some(10));
    assert_eq!(wait(25_599, Some(32_000)), Some(10));
    assert_eq!(wait(25_600, Some(32_000)), Some(1));
}

#[test]
fn codex_has_no_absolute_trigger_and_respects_both_backstop_limits() {
    let due = |used, window| delay(Provider::Codex, used, window).is_some();
    assert!(!due(400_000, None));
    assert!(!due(94_999, Some(100_000)));
    assert!(due(95_000, Some(100_000)));
    assert!(!due(389_999, Some(400_000)));
    assert!(due(390_000, Some(400_000)));
    assert!(due(401_000, Some(400_000)));
}

#[tokio::test]
async fn foreground_aborts_idle_work_without_erasing_a_new_manual_job() {
    let jobs = Jobs::default();
    let (started, entered) = oneshot::channel();
    let (running, stopped) = oneshot::channel::<()>();
    jobs.spawn(11, 7, Some(Duration::ZERO), async move {
        let _running = running;
        started.send(()).expect("foreground is waiting");
        pending().await
    })
    .expect("idle job");
    entered.await.expect("entered idle work");
    assert_eq!(jobs.status(11, Some(7)), Some("compacting"));
    jobs.cancel(11);
    jobs.spawn(11, 8, None, pending()).expect("replacement");
    assert!(
        tokio::time::timeout(Duration::from_secs(1), stopped)
            .await
            .expect("idle work cancelled")
            .is_err()
    );
    jobs.cancel(11);
    assert_eq!(jobs.status(11, Some(7)), Some("busy"));
    assert_eq!(jobs.status(11, Some(8)), Some("compacting"));
    assert_eq!(jobs.spawn(11, 8, None, pending()), Err(Fault::Conflict));
}

#[tokio::test]
async fn sleeping_timers_neither_block_manual_work_nor_reserve_slots() {
    let jobs = Jobs::default();
    for id in 0..=MAX_RUNNING as i64 {
        jobs.spawn(id, 1, Some(Duration::from_secs(180)), pending())
            .expect("timer");
        assert_eq!(jobs.status(id, Some(1)), None);
    }
    for id in 0..MAX_RUNNING as i64 {
        jobs.spawn(id, 1, None, pending())
            .expect("explicit request wins over timer");
    }
    assert_eq!(
        jobs.spawn(MAX_RUNNING as i64, 1, None, pending()),
        Err(Fault::Limited)
    );
}

#[tokio::test]
async fn failures_are_private_to_the_requested_account_and_clear_on_a_new_turn() {
    let jobs = Jobs::default();
    let (finished, done) = oneshot::channel();
    jobs.spawn(19, 1, None, async move {
        finished.send(()).expect("waiting for outcome");
        Err(Fault::Unavailable)
    })
    .expect("admitted");
    done.await.expect("job finished");
    assert_eq!(jobs.status(19, Some(1)), Some("failed"));
    assert_eq!(jobs.status(19, Some(2)), None);
    assert_eq!(jobs.status(19, None), None);
    jobs.cancel(19);
    assert_eq!(jobs.status(19, Some(1)), None);
}
