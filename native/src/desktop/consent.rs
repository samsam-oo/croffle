//! What the user allows on this computer holds for one engine and one device
//! key. Every change of either starts a new epoch.

#[cfg(any(target_os = "macos", windows, test))]
use std::pin::pin;

use tokio::sync::{RwLock, RwLockReadGuard, watch};

#[cfg(any(target_os = "macos", windows, test))]
use crate::FORBIDDEN;

pub(super) struct Consent {
    epoch: watch::Sender<u64>,
    /// Held for writing while the device key changes, and for reading by work
    /// that uses it.
    key: RwLock<()>,
}

impl Consent {
    pub(super) fn new() -> Self {
        Self {
            epoch: watch::Sender::new(0),
            key: RwLock::new(()),
        }
    }

    pub(super) fn epoch(&self) -> u64 {
        *self.epoch.borrow()
    }

    /// Ends the current epoch, and with it everything allowed in it.
    pub(super) fn revoke(&self) {
        self.epoch.send_modify(|epoch| *epoch += 1);
    }

    pub(super) async fn revoked(&self, epoch: u64) {
        let mut epochs = self.epoch.subscribe();
        // Drop the guard returned by `wait_for` before returning.
        let _ = epochs.wait_for(|now| *now != epoch).await;
    }

    /// Keeps the device key as it is; `None` when `epoch` has ended.
    pub(super) async fn hold(&self, epoch: u64) -> Option<RwLockReadGuard<'_, ()>> {
        let held = self.key.read().await;
        (self.epoch() == epoch).then_some(held)
    }

    /// Runs `change` of the device key once nothing uses the old one.
    /// `revoke` ends the epoch before, and again after, for what began while
    /// this waited.
    pub(super) async fn change<T>(&self, revoke: impl Fn(), change: impl Future<Output = T>) -> T {
        revoke();
        let _changing = self.key.write().await;
        let result = change.await;
        revoke();
        result
    }

    /// Runs `work` in `epoch` only. If the epoch ends meanwhile, `stop` tells
    /// the work to end; it is not dropped halfway.
    #[cfg(any(target_os = "macos", windows, test))]
    pub(super) async fn run<T>(
        &self,
        epoch: u64,
        stop: impl Fn(),
        work: impl Future<Output = Result<T, &'static str>>,
    ) -> Result<T, &'static str> {
        let _held = self.hold(epoch).await.ok_or(FORBIDDEN)?;
        let mut work = pin!(work);
        // The work first: `stop` reaches only what has begun.
        let result = tokio::select! {
            biased;
            result = &mut work => result,
            () = self.revoked(epoch) => {
                stop();
                work.await
            }
        };
        if self.epoch() == epoch {
            return result;
        }
        stop();
        Err(FORBIDDEN)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use tauri::async_runtime::block_on;
    use tokio::sync::Notify;

    use super::*;

    #[test]
    fn work_allowed_before_a_change_never_begins() {
        let consent = Consent::new();
        let epoch = consent.epoch();
        consent.revoke();
        let began = Cell::new(false);
        let work = async {
            began.set(true);
            Ok(())
        };
        assert_eq!(block_on(consent.run(epoch, || {}, work)), Err(FORBIDDEN));
        assert!(!began.get());
        assert!(block_on(consent.hold(epoch)).is_none());
    }

    #[test]
    fn a_new_key_waits_until_running_work_was_stopped() {
        let consent = Consent::new();
        let stopped = Notify::new();
        let ended = Cell::new(false);
        let work = async {
            stopped.notified().await;
            ended.set(true);
            Ok(())
        };
        let run = consent.run(consent.epoch(), || stopped.notify_one(), work);
        let change = consent.change(|| consent.revoke(), async { ended.get() });
        let (result, ended_before) = block_on(async { tokio::join!(run, change) });
        assert_eq!(result, Err(FORBIDDEN));
        assert!(ended_before);
    }

    #[test]
    fn what_is_allowed_while_the_key_changes_ends_with_the_change() {
        let consent = Consent::new();
        let during = block_on(consent.change(|| consent.revoke(), async { consent.epoch() }));
        assert!(block_on(consent.hold(during)).is_none());
        assert!(block_on(consent.hold(consent.epoch())).is_some());
    }
}
