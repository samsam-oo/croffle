//! Bounded per-workspace compaction. Sleeping timers cost no CLI slot and
//! do not make a chat busy. Only an explicit request occupies the chat's
//! line and lease: idle work can always be dropped for a foreground turn.

mod work;

use std::collections::hash_map::Entry::Occupied;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use crate::db::PgPool;
use tokio::sync::{Semaphore, oneshot};
use tokio::task::{self, AbortHandle, Id};

use crate::Fault;
use crate::ai::Ai;
use crate::ai::data::{Attempt, Provider};
use crate::chat::Chat;
use crate::config::ApprovalMode;

const MAX_RUNNING: usize = 2;
const MAX_TRACKED: usize = 64;

#[derive(Clone)]
pub(in crate::ai) struct Jobs {
    state: Arc<Mutex<State>>,
    slots: Arc<Semaphore>,
}

impl Default for Jobs {
    fn default() -> Self {
        Self {
            state: Arc::default(),
            slots: Arc::new(Semaphore::new(MAX_RUNNING)),
        }
    }
}

#[derive(Default)]
struct State {
    tasks: HashMap<i64, Entry>,
    failures: VecDeque<(i64, i64)>,
}

struct Entry {
    account: i64,
    phase: Phase,
    task: AbortHandle,
}

#[derive(PartialEq, Eq)]
enum Phase {
    Sleeping,
    Automatic,
    Manual,
}

impl Jobs {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(in crate::ai) fn cancel(&self, session: i64) {
        let mut state = self.lock();
        state.failures.retain(|&(id, _)| id != session);
        if let Occupied(entry) = state.tasks.entry(session)
            && entry.get().phase != Phase::Manual
        {
            entry.remove().task.abort();
        }
    }

    pub(in crate::ai) fn status(&self, session: i64, account: Option<i64>) -> Option<&'static str> {
        let state = self.lock();
        if let Some(entry) = state.tasks.get(&session)
            && entry.phase != Phase::Sleeping
        {
            return Some(if Some(entry.account) == account {
                "compacting"
            } else {
                "busy"
            });
        }
        state
            .failures
            .contains(&(session, account?))
            .then_some("failed")
    }

    /// Returns whether compaction is near enough to skip preparing a CLI.
    /// Keep any one-message model override in memory only, with this timer.
    pub(in crate::ai) fn schedule(
        &self,
        ai: &Ai,
        pool: &PgPool,
        session: i64,
        attempt: &Attempt,
        reading: (i64, i64, Option<i64>),
        fallback: ApprovalMode,
    ) -> bool {
        let (turn, used, window) = reading;
        let set = ai.settings.autocompact.tokens(&attempt.model);
        let Some(delay) = delay(attempt.provider, used, window, set) else {
            return false;
        };
        let work = work::Work::new(ai, pool, session, attempt.account_id, fallback);
        self.spawn(
            session,
            attempt.account_id,
            Some(delay),
            work.automatic(turn, attempt.clone()),
        )
        .is_ok()
            && delay <= Duration::from_secs(10)
    }

    /// The worker owns lease acquisition even if the client disconnects
    /// mid-request. Await only admission, never a login probe or a model.
    pub(in crate::ai) async fn manual(
        &self,
        ai: &Ai,
        pool: &PgPool,
        chat: &Chat,
        session: i64,
        account: i64,
    ) -> Result<(), Fault> {
        let (tx, rx) = oneshot::channel();
        let work = work::Work::new(ai, pool, session, account, chat.approval_default());
        self.spawn(session, account, None, work.manual(chat.clone(), tx))?;
        rx.await.map_err(|_| Fault::Unavailable)?
    }

    fn spawn(
        &self,
        session: i64,
        account: i64,
        timer: Option<Duration>,
        work: impl Future<Output = Result<(), Fault>> + Send + 'static,
    ) -> Result<(), Fault> {
        let mut state = self.lock();
        if let Some(current) = state.tasks.get(&session) {
            if timer.is_some() || current.phase != Phase::Sleeping {
                return Err(Fault::Conflict);
            }
        } else if timer.is_some() && state.tasks.len() >= MAX_TRACKED {
            return Err(Fault::Limited);
        }
        let slot = if timer.is_none() {
            Some(
                self.slots
                    .clone()
                    .try_acquire_owned()
                    .map_err(|_| Fault::Limited)?,
            )
        } else {
            None
        };
        let jobs = self.clone();
        let handle = tokio::spawn(async move {
            let mut running = Running {
                jobs: &jobs,
                session,
                id: task::id(),
                failed: false,
            };
            let _slot = if let Some(delay) = timer {
                tokio::time::sleep(delay).await;
                let Ok(slot) = jobs.slots.clone().try_acquire_owned() else {
                    return;
                };
                let mut state = jobs.lock();
                let Some(entry) = state
                    .tasks
                    .get_mut(&session)
                    .filter(|e| e.task.id() == running.id)
                else {
                    return;
                };
                entry.phase = Phase::Automatic;
                Some(slot)
            } else {
                slot
            };
            running.failed = work.await.is_err();
        });
        let entry = Entry {
            account,
            phase: if timer.is_some() {
                Phase::Sleeping
            } else {
                Phase::Manual
            },
            task: handle.abort_handle(),
        };
        if let Some(sleeping) = state.tasks.insert(session, entry) {
            sleeping.task.abort();
        }
        state.failures.retain(|&key| key != (session, account));
        Ok(())
    }
}

/// A cancelled task may finish *after* a replacement was admitted. Never
/// remove that replacement or report the displaced task's failure for it.
struct Running<'a> {
    jobs: &'a Jobs,
    session: i64,
    id: Id,
    failed: bool,
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        let mut state = self.jobs.lock();
        if let Occupied(entry) = state.tasks.entry(self.session)
            && entry.get().task.id() == self.id
        {
            let finished = entry.remove();
            if self.failed {
                if state.failures.len() == MAX_TRACKED {
                    state.failures.pop_front();
                }
                state.failures.push_back((self.session, finished.account));
            }
        }
    }
}

/// `window` is what the CLI reported, and `set` where the engine has Claude
/// Code compact during a turn, if it does: a context close to the smaller of
/// the two is about to be compacted in the next turn, on the user's time.
fn delay(provider: Provider, used: i64, window: Option<i64>, set: Option<i64>) -> Option<Duration> {
    let mut window = window.filter(|&size| size > 0);
    if provider == Provider::Claude {
        window = window.into_iter().chain(set).min();
    }
    // Codex maintains its own thread. Intervene only at the measured
    // backstop, and never mutate a thread in place from an idle task.
    let seconds = match provider {
        Provider::Codex => {
            let size = window?;
            if used < size - (size / 20).min(10_000) {
                return None;
            }
            1
        }
        Provider::Claude if window.is_some_and(|size| at_least(used, size, 80)) => 1,
        Provider::Claude if window.is_some_and(|size| at_least(used, size, 70)) => 10,
        Provider::Claude
            if used >= 100_000 || window.is_some_and(|size| at_least(used, size, 50)) =>
        {
            180
        }
        Provider::Claude => return None,
    };
    Some(Duration::from_secs(seconds))
}

fn at_least(used: i64, size: i64, percent: i128) -> bool {
    i128::from(used) * 100 >= i128::from(size) * percent
}

#[cfg(test)]
mod tests;
