//! Installation-wide admission, shared with node and ACP transports.
//!
//! SIGUSR1 keeps interactive follow-ups working until idle. SIGTERM and
//! Ctrl-C refuse new work and give accepted work a bounded grace period.

pub use croffle_engine_core::drain::{Drain, Pass};

#[cfg(test)]
use crate::Fault;

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    const WAIT: Duration = Duration::from_secs(5);

    #[tokio::test]
    async fn draining_accepts_follow_ups_until_idle_but_no_automatic_turn() {
        let drain = Drain::default();
        let reply = drain.interactive().expect("open gate grants");
        let scheduled = drain.automatic().expect("open gate grants");
        let mut finished = std::pin::pin!(drain.finish());
        // The first poll closes the gate while work still runs.
        assert!(
            tokio::time::timeout(Duration::ZERO, &mut finished)
                .await
                .is_err()
        );
        assert_eq!(drain.automatic().err(), Some(Fault::Unavailable));
        // A follow-up sent during the reply is still accepted and waited
        // for, even after the work it followed has ended.
        let follow_up = drain.interactive().expect("follow-up while draining");
        drop(reply);
        drop(scheduled);
        assert!(
            tokio::time::timeout(Duration::from_millis(20), &mut finished)
                .await
                .is_err(),
            "the follow-up is waited for"
        );
        drop(follow_up);
        tokio::time::timeout(WAIT, finished)
            .await
            .expect("drained in time");
        assert_eq!(drain.active(), 0);
        // Sealed once idle: nothing starts after the engine decided to exit.
        assert_eq!(drain.interactive().err(), Some(Fault::Unavailable));
        assert_eq!(drain.automatic().err(), Some(Fault::Unavailable));
    }

    #[tokio::test]
    async fn an_idle_engine_drains_at_once() {
        let drain = Drain::default();
        drop(drain.interactive().expect("open gate grants"));
        tokio::time::timeout(WAIT, drain.finish())
            .await
            .expect("drained at once");
        assert_eq!(drain.interactive().err(), Some(Fault::Unavailable));
    }
}
