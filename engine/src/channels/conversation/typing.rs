//! Shows people that the bot is typing, from the moment a message is
//! accepted until its answer is posted or given up.
//!
//! Discord has a typing indicator and Slack a status, but only in threads.
//! Where Slack has none or refuses it, a message saying so is posted at
//! once and becomes the answer. A task of its own ([`show`]) keeps the
//! indicator up, so thinking never waits for it, and is never aborted: a
//! message it is still posting would otherwise stay. Whatever it left there
//! is a [`Shown`], which takes itself down when dropped, so an error or an
//! aborted turn needs no cleanup of its own.
//!
//! All of it is best effort and none of it fails a turn. Every call goes
//! through [`commands::deliver`] and its checks as the turn's own
//! connection, so one that was changed or turned off while the bot is
//! typing can take nothing down any more: a message stays then, while an
//! indicator or a status ends by itself.

use std::sync::Arc;
use std::time::Duration;

use sqlx::PgPool;
use tokio::runtime::Handle;
use tokio::sync::oneshot::{self, error::TryRecvError};
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep, sleep_until, timeout};

use super::{Connection, Incoming, Operation, Rules, commands};
use crate::Fault;
#[cfg(test)]
use crate::channels::{discord, slack};

/// A second of the times below, in milliseconds; tests pass it faster.
const SECOND: u64 = if cfg!(test) { 20 } else { 1000 };
/// Until Discord's indicator, which fades after ten seconds, is renewed and
/// until a status that may not have arrived is tried again.
pub(super) const RENEW: Duration = Duration::from_millis(7 * SECOND);
/// Until Slack's status, which it drops after two minutes, is renewed.
const RENEW_STATUS: Duration = Duration::from_millis(90 * SECOND);
/// Between two tries to delete a message.
const PAUSE: Duration = Duration::from_millis(2 * SECOND);
/// Most tries to take something down.
const TRIES: usize = 3;
/// Longest an answer waits for a call about the indicator.
pub(super) const WAIT: Duration = Duration::from_secs(3);

/// The indicator of one turn. Dropping it ends it, too.
pub(super) struct Typing(Option<Running>);

struct Running {
    /// Dropped to end the task.
    stop: oneshot::Sender<()>,
    task: JoinHandle<Option<Shown>>,
}

impl Typing {
    /// Starts typing where the answer to `m` in `thread` will be, if the
    /// rules ask for it.
    pub(super) fn start(
        pool: &PgPool,
        c: &Connection,
        m: &Incoming,
        rules: &Rules,
        thread: Option<&str>,
    ) -> Self {
        if !rules.typing {
            return Self(None);
        }
        let slack = c.config.provider == "slack";
        // On Discord the answer starts the thread of a message, which until
        // then is in the room. On Slack every message can have a status.
        let thread = thread.filter(|id| slack || m.thread.is_some() || *id != m.id);
        let spot = Arc::new(Spot {
            pool: pool.clone(),
            c: c.clone(),
            channel: m.room.clone(),
            thread: thread.map(str::to_owned),
            slack,
            #[cfg(test)]
            api: if slack {
                slack::TEST_API.try_with(Clone::clone).ok()
            } else {
                discord::TEST_API.try_with(Clone::clone).ok()
            },
        });
        let (stop, stopped) = oneshot::channel();
        let task = tokio::spawn(show(spot, stopped));
        Self(Some(Running { stop, task }))
    }

    /// Posts the answer `reply` in place of the indicator and returns its
    /// message ID. It is posted at most once: when Slack does not say
    /// whether the message it was to replace has become the answer, only
    /// after that message is known to be gone.
    pub(super) async fn post(
        self,
        pool: &PgPool,
        c: &Connection,
        reply: &Operation,
    ) -> Result<String, Fault> {
        let Some(mut shown) = self.stop().await else {
            return commands::deliver(pool, c, reply).await;
        };
        let Some(draft) = shown.draft() else {
            // The answer clears the status.
            let posted = commands::deliver(pool, c, reply).await;
            if posted.is_ok() {
                shown.keep();
            } else {
                shown.clear().await;
            }
            return posted;
        };
        let finish = Operation {
            op: "finish_draft".to_owned(),
            message: draft.to_owned(),
            ..reply.clone()
        };
        let finished = commands::deliver(pool, c, &finish).await;
        if finished.is_ok() {
            shown.keep();
            return finished;
        }
        // Refused also for an answer that only a new message can show.
        let gone = shown.clear().await;
        if finished == Err(Fault::Unavailable) && !gone {
            return finished;
        }
        commands::deliver(pool, c, reply).await
    }

    /// Stops typing without an answer.
    pub(super) async fn clear(self) {
        if let Some(shown) = self.stop().await {
            shown.clear().await;
        }
    }

    /// Ends the task and returns what it left. After [`WAIT`] it is left to
    /// finish by itself and to take down what it posted.
    async fn stop(self) -> Option<Shown> {
        let Running { stop, task } = self.0?;
        drop(stop);
        timeout(WAIT, task).await.ok()?.ok()?
    }
}

/// Where the indicator is.
struct Spot {
    pool: PgPool,
    c: Connection,
    channel: String,
    thread: Option<String>,
    slack: bool,
    /// The loopback API of the test that started typing.
    #[cfg(test)]
    api: Option<url::Url>,
}

impl Spot {
    fn op(&self, op: &str) -> Operation {
        Operation {
            op: op.to_owned(),
            channel: self.channel.clone(),
            thread: self.thread.clone(),
            ..Operation::default()
        }
    }

    async fn deliver(&self, op: &Operation) -> Result<String, Fault> {
        let delivered = commands::deliver(&self.pool, &self.c, op);
        #[cfg(test)]
        if let Some(api) = self.api.clone() {
            return if self.slack {
                slack::TEST_API.scope(api, delivered).await
            } else {
                discord::TEST_API.scope(api, delivered).await
            };
        }
        delivered.await
    }

    /// Whether `op` certainly took down what was shown.
    async fn undo(&self, op: &Operation) -> bool {
        for _ in 0..TRIES {
            match self.deliver(op).await {
                Ok(_) => return true,
                // A status ends by itself, and may be that of the next turn
                // by the time of another try.
                Err(Fault::Unavailable | Fault::Limited) if op.op == "discard_draft" => {
                    sleep(PAUSE).await;
                }
                Err(_) => break,
            }
        }
        tracing::warn!(connection = self.c.id, "channel typing not cleared");
        false
    }
}

/// Something that stays in the chat unless `undo` is done.
struct Shown {
    spot: Arc<Spot>,
    undo: Option<Operation>,
}

impl Shown {
    /// The message to replace, if this is one and not a status.
    fn draft(&self) -> Option<&str> {
        let undo = self.undo.as_ref()?;
        (undo.op == "discard_draft").then_some(undo.message.as_str())
    }

    fn keep(&mut self) {
        self.undo = None;
    }

    /// Takes it down; whether that is certain within [`WAIT`]. It goes on
    /// after that.
    async fn clear(mut self) -> bool {
        match self.undo() {
            Some(task) => matches!(timeout(WAIT, task).await, Ok(Ok(true))),
            None => false,
        }
    }

    fn undo(&mut self) -> Option<JoinHandle<bool>> {
        let op = self.undo.take()?;
        let spot = Arc::clone(&self.spot);
        // There is no runtime left when the engine stops.
        let runtime = Handle::try_current().ok()?;
        Some(runtime.spawn(async move { spot.undo(&op).await }))
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        drop(self.undo());
    }
}

/// Shows typing at `spot` until `stop`; returns what is still there then.
async fn show(spot: Arc<Spot>, mut stop: oneshot::Receiver<()>) -> Option<Shown> {
    let leave = |undo: Operation| Shown {
        spot: Arc::clone(&spot),
        undo: Some(undo),
    };
    let mut shown = None;
    if !spot.slack || spot.thread.is_some() {
        let typing = spot.op("typing");
        let renew = if spot.slack { RENEW_STATUS } else { RENEW };
        loop {
            let started = Instant::now();
            let sent = timeout(WAIT, spot.deliver(&typing)).await;
            let next = match sent.unwrap_or(Err(Fault::Unavailable)) {
                Ok(_) => renew,
                Err(Fault::Unavailable | Fault::Limited) => RENEW,
                // Refused, so another try would be, too.
                Err(fault) => {
                    tracing::debug!(connection = spot.c.id, fault = %fault, "no typing status");
                    break;
                }
            };
            if spot.slack && shown.is_none() {
                shown = Some(leave(spot.op("stop_typing")));
            }
            tokio::select! {
                _ = &mut stop => return shown,
                () = sleep_until(started + next) => {}
            }
        }
    }
    if spot.slack {
        if stop.try_recv() != Err(TryRecvError::Empty) {
            return shown;
        }
        // Neither cut short nor repeated: either could leave a message that
        // nothing takes down.
        match spot.deliver(&spot.op("draft")).await {
            Ok(id) => {
                shown = Some(leave(Operation {
                    message: id,
                    ..spot.op("discard_draft")
                }));
            }
            Err(fault) => {
                tracing::warn!(connection = spot.c.id, fault = %fault, "channel typing not shown");
            }
        }
    }
    let _ = stop.await;
    shown
}
