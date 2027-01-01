//! Installation-wide admission and reconnect signals. Development reloads
//! allow interactive follow-ups; a production stop refuses all new work.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::watch;

use crate::Fault;

/// Maximum time accepted work gets to finish on SIGTERM or Ctrl-C.
pub const WORK_GRACE: Duration = Duration::from_secs(5);
/// Shared deadline for notifying and closing connections after work drains.
pub const CLOSE_GRACE: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Default)]
struct Gate {
    closed: bool,
    sealed: bool,
    stopping: bool,
    reconnect: bool,
    active: usize,
    generation: u64,
}

/// One gate for the installation, shared by all workspace and transport clones.
#[derive(Clone)]
pub struct Drain(Arc<watch::Sender<Gate>>);

impl Default for Drain {
    fn default() -> Self {
        Self(Arc::new(watch::Sender::new(Gate::default())))
    }
}

impl Drain {
    /// A new automatic turn, refused during either kind of drain.
    pub fn automatic(&self) -> Result<Pass, Fault> {
        self.take(|gate| !gate.closed)
    }

    /// A user's new work, accepted during development reloads until idle.
    pub fn interactive(&self) -> Result<Pass, Fault> {
        self.take(|gate| !gate.sealed && !gate.stopping)
    }

    /// Approvals for accepted work remain usable until the idle seal.
    pub fn continuation(&self) -> Result<Pass, Fault> {
        self.take(|gate| !gate.sealed && !gate.reconnect)
    }

    fn take(&self, allowed: impl Fn(&Gate) -> bool) -> Result<Pass, Fault> {
        let taken = self.0.send_if_modified(|gate| {
            if !allowed(gate) {
                return false;
            }
            gate.active += 1;
            gate.generation += 1;
            true
        });
        if taken {
            Ok(Pass(Arc::clone(&self.0)))
        } else {
            Err(Fault::Unavailable)
        }
    }

    pub fn active(&self) -> usize {
        self.0.borrow().active
    }

    /// Readiness becomes false only for production stops, not dev reloads.
    pub fn stopping(&self) -> bool {
        self.0.borrow().stopping
    }

    /// Refuse new automatic work before waiting for existing work.
    pub fn reload(&self) {
        self.0.send_modify(|gate| gate.closed = true);
    }

    /// Refuse all new work in the same atomic step, across every workspace.
    pub fn stop(&self) {
        self.0.send_modify(|gate| {
            gate.closed = true;
            gate.stopping = true;
        });
    }

    /// Wait for accepted work without sealing interactive admission yet.
    pub async fn idle(&self) {
        let mut gate = self.0.subscribe();
        let _ = gate.wait_for(|gate| gate.active == 0).await;
    }

    /// An idle snapshot for checking durable work outside the gate's lock.
    pub fn idle_generation(&self) -> Option<u64> {
        let gate = self.0.borrow();
        (gate.active == 0).then_some(gate.generation)
    }

    /// Seal only if no work was admitted since an external idle check.
    /// A short-lived pass may have committed a new ACP session meanwhile.
    pub fn seal(&self, generation: u64) -> bool {
        self.0.send_if_modified(|gate| {
            if gate.active > 0 || gate.generation != generation {
                return false;
            }
            gate.sealed = true;
            true
        })
    }

    /// Close automatic admission, wait for all passes, and seal atomically.
    pub async fn finish(&self) {
        self.reload();
        loop {
            self.idle().await;
            if let Some(generation) = self.idle_generation()
                && self.seal(generation)
            {
                return;
            }
        }
    }

    /// Begin transport shutdown after the work deadline. Late subscribers
    /// observe the same signal; no wake-up can be lost during authentication.
    pub fn reconnect(&self) {
        self.0.send_modify(|gate| gate.reconnect = true);
    }

    pub async fn reconnecting(&self) {
        let mut gate = self.0.subscribe();
        let _ = gate.wait_for(|gate| gate.reconnect).await;
    }
}

/// Holds accepted work until its durable outcome has been recorded.
pub struct Pass(Arc<watch::Sender<Gate>>);

impl Drop for Pass {
    fn drop(&mut self) {
        self.0.send_modify(|gate| gate.active -= 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_durable_worker_cannot_be_hidden_by_a_short_lived_admission() {
        let drain = Drain::default();
        drain.reload();
        let checked = drain.idle_generation().expect("initially idle");
        let accepted = drain.interactive().expect("development follow-up");
        // Simulate an ACP start committing while the external idle query ran.
        drop(accepted);
        assert!(
            !drain.seal(checked),
            "durable workers must be checked again"
        );
        let checked = drain.idle_generation().expect("idle again");
        assert!(drain.seal(checked));
        assert_eq!(drain.interactive().err(), Some(Fault::Unavailable));
    }

    #[tokio::test]
    async fn stopping_refuses_new_work_without_discarding_accepted_work() {
        let drain = Drain::default();
        let member = drain.clone();
        let accepted = member.interactive().expect("accepted before stop");
        drain.stop();
        assert_eq!(member.interactive().err(), Some(Fault::Unavailable));
        assert_eq!(member.automatic().err(), Some(Fault::Unavailable));
        let approval = member
            .continuation()
            .expect("accepted work can be approved");
        let mut finish = std::pin::pin!(drain.finish());
        assert!(
            tokio::time::timeout(Duration::ZERO, &mut finish)
                .await
                .is_err()
        );
        drop(accepted);
        assert!(
            tokio::time::timeout(Duration::ZERO, &mut finish)
                .await
                .is_err()
        );
        drop(approval);
        finish.await;
        assert_eq!(member.continuation().err(), Some(Fault::Unavailable));
        assert!(drain.stopping());
        // Both existing and late transports must observe reconnect.
        drain.reconnect();
        member.reconnecting().await;
        drain.reconnecting().await;
    }
}
