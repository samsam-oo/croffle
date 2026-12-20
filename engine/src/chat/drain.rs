//! The drain gate of a reloading engine: lets the work this engine has
//! accepted finish before it exits, without starting automatic work.
//!
//! Every piece of work keeps a [`Pass`] until it is done: a user's message
//! from before it takes its place in a session's line until its reply, and
//! the node action it hands back, are done; an approved action until it
//! has run; an automatic turn until it ends. [`Drain::finish`] closes the
//! gate and resolves once no pass is left, sealing the gate in the same
//! atomic step. While it is closed, [`Drain::automatic`] is refused with
//! `Unavailable`, so no scheduled prompt, reminder, or bot work starts,
//! but [`Drain::interactive`] still grants users' messages (follow-ups
//! sent during a reply included) and approvals as long as any pass is
//! alive; they are answered before the engine exits. Only once the gate is
//! sealed, idle and about to exit, is `interactive` refused too. Taking a
//! pass and sealing are one atomic step each, so a message either got its
//! pass before the seal, and is waited for, or is refused.
//!
//! Only a development reload (`SIGUSR1`, see `main.rs`) drains; a stop
//! signal still stops the engine at once.

use std::sync::Arc;

use tokio::sync::watch;

use crate::Fault;

#[derive(Clone, Copy, Default)]
struct Gate {
    /// No automatic turn starts.
    closed: bool,
    /// Closed and empty: the engine is about to exit.
    sealed: bool,
    /// Passes alive.
    active: usize,
}

/// The drain gate shared by every clone of the chat.
#[derive(Clone)]
pub struct Drain(Arc<watch::Sender<Gate>>);

impl Default for Drain {
    fn default() -> Self {
        Self(Arc::new(watch::Sender::new(Gate::default())))
    }
}

impl Drain {
    /// A pass for an automatic turn; `Unavailable` once the gate is closed.
    pub fn automatic(&self) -> Result<Pass, Fault> {
        self.take(|gate| !gate.closed)
    }

    /// A pass for a user's message or decision: still granted while the
    /// gate is closed, `Unavailable` only once the drain has finished.
    pub fn interactive(&self) -> Result<Pass, Fault> {
        self.take(|gate| !gate.sealed)
    }

    fn take(&self, allowed: impl Fn(&Gate) -> bool) -> Result<Pass, Fault> {
        let taken = self.0.send_if_modified(|gate| {
            if !allowed(gate) {
                return false;
            }
            gate.active += 1;
            true
        });
        if taken {
            Ok(Pass(Arc::clone(&self.0)))
        } else {
            Err(Fault::Unavailable)
        }
    }

    /// Passes alive now.
    pub fn active(&self) -> usize {
        self.0.borrow().active
    }

    /// Closes the gate and resolves once every pass is dropped, sealing it.
    pub async fn finish(&self) {
        self.0.send_modify(|gate| gate.closed = true);
        let mut gate = self.0.subscribe();
        loop {
            // The sender lives in `self`, so the channel never closes here.
            let _ = gate.wait_for(|gate| gate.active == 0).await;
            let sealed = self.0.send_if_modified(|gate| {
                if gate.active > 0 {
                    return false;
                }
                gate.sealed = true;
                true
            });
            if sealed {
                return;
            }
        }
    }
}

/// Keeps a draining engine running while it lives.
pub struct Pass(Arc<watch::Sender<Gate>>);

impl Drop for Pass {
    fn drop(&mut self) {
        self.0.send_modify(|gate| gate.active -= 1);
    }
}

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
