//! The Slack agent session of an answer to a person in a thread, and its
//! plan ([`super::plan`]), a stream that takes the answer in the end.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::Notify;
use tokio::sync::oneshot::{self, error::TryRecvError};
use tokio::time::{Instant, sleep_until};

use super::plan::Plan;
use super::{Left, PLAN, RENEW, RENEW_STATUS, Shown, Spot, Step};
use crate::Fault;
use crate::channels::slack::agent::Action;

/// Until a plan is given up. Slack ends every stream after ten minutes.
pub(in crate::channels::conversation) const EXPIRY: Duration =
    Duration::from_secs(if cfg!(test) { 5 } else { 540 });

/// What a session shows, and to whom.
pub(super) struct Stages {
    pub(super) user: String,
    /// The person's workspace, which a stream in a channel has to name.
    pub(super) team: Option<String>,
    /// Whether the answer may be a stream.
    pub(super) streams: bool,
    plan: Mutex<Plan>,
    changed: Notify,
}

impl Stages {
    pub(super) fn new(user: &str, team: Option<&str>, streams: bool) -> Self {
        Self {
            user: user.to_owned(),
            team: team.map(str::to_owned),
            streams,
            plan: Mutex::new(Plan::new()),
            changed: Notify::new(),
        }
    }

    pub(super) fn plan(&self) -> MutexGuard<'_, Plan> {
        self.plan.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn step(&self, step: Step) {
        self.plan().step(step);
        self.changed.notify_one();
    }
}

/// Keeps the session of `spot` working until `stop` and returns what is
/// there then; `None` if Slack has no sessions here, or never says so.
///
/// The plan starts after [`PLAN`], which a quick answer never reaches, or
/// with the first lookup. That is tried once: a start whose outcome is
/// unknown may have left a plan, though never an answer.
pub(super) async fn follow(
    spot: &Arc<Spot>,
    stages: &Stages,
    stop: &mut oneshot::Receiver<()>,
) -> Option<Shown> {
    let mut shown = Shown::new(spot, Left::Nothing);
    // When the session or the plan needs the next call.
    let mut due = Instant::now();
    let mut start = stages.streams.then(|| due + PLAN);
    let mut expires = due;
    let mut refused = false;
    // Whether one more unclear answer means that there are no sessions:
    // Slack names no error for an app that is not an agent.
    let mut doubted = false;
    let mut working = false;
    loop {
        if let Left::Plan(ts) = &shown.left {
            if Instant::now() >= expires {
                shown.retire().await;
                due = Instant::now();
                continue;
            }
            due = expires;
            let chunks = if refused {
                Vec::new()
            } else {
                stages.plan().changes()
            };
            if !chunks.is_empty() {
                let append = Action::Append {
                    ts,
                    chunks: &chunks,
                };
                match spot.hurry(append).await {
                    Ok(_) => {}
                    // Tasks have IDs, so a second time changes nothing.
                    Err(Fault::Unavailable | Fault::Limited) => {
                        stages.plan().resend();
                        due = expires.min(Instant::now() + RENEW);
                    }
                    // Slack closed the stream, for whatever reason: only
                    // its stop event tells of a stop. Nothing shows from
                    // here on, and the answer will be a message.
                    Err(Fault::Conflict) => {
                        shown.left = Left::Session;
                        shown.clear().await;
                        return Some(shown);
                    }
                    // The plan is still open and can take the answer.
                    Err(fault) => {
                        tracing::debug!(connection = spot.c.id, fault = %fault, "plan not updated");
                        refused = true;
                    }
                }
            }
        } else if Instant::now() >= due {
            let next = match spot.hurry(Action::Processing).await {
                Ok(_) => {
                    working = true;
                    RENEW_STATUS
                }
                Err(Fault::Unavailable | Fault::Limited) if doubted && !working => {
                    shown.clear().await;
                    return None;
                }
                Err(Fault::Unavailable | Fault::Limited) => {
                    doubted = true;
                    RENEW
                }
                Err(fault) => {
                    tracing::debug!(connection = spot.c.id, fault = %fault, "no agent session");
                    return None;
                }
            };
            shown.left = Left::Session;
            due = Instant::now() + next;
        }
        if stop.try_recv() != Err(TryRecvError::Empty) {
            return Some(shown);
        }
        if start.is_some_and(|at| Instant::now() >= at || stages.plan().looked_up()) {
            start = None;
            expires = Instant::now() + EXPIRY;
            let chunks = stages.plan().changes();
            let action = Action::Start {
                user: &stages.user,
                team: stages.team.as_deref(),
                chunks: &chunks,
            };
            // Not cut short: without its ID nothing could end the plan.
            match spot.agent(action).await {
                Ok(ts) => {
                    working = true;
                    shown.left = Left::Plan(ts);
                    continue;
                }
                Err(fault) => {
                    tracing::debug!(connection = spot.c.id, fault = %fault, "no plan");
                }
            }
        }
        tokio::select! {
            _ = &mut *stop => return Some(shown),
            () = stages.changed.notified() => {}
            () = sleep_until(start.map_or(due, |at| at.min(due))) => {}
        }
    }
}
