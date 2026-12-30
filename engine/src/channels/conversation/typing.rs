//! Shows people that the bot is at work, from the moment a message is
//! accepted until its answer is posted or given up.
//!
//! Discord has a typing indicator. In a Slack thread a person sees an agent
//! session, and for an answer that takes longer a plan of the stages it
//! reached ([`session`]). Where Slack has no sessions, and for bots, there is
//! the older status, also in threads only. Where it has none or refuses it, a
//! message saying so is posted at once and becomes the answer. A task of its
//! own ([`show`]) keeps all this up, so thinking never waits for it, and is
//! never aborted: a message it is still posting would otherwise stay.
//! Whatever it left there is a [`Shown`], which takes itself down when
//! dropped, so an error or an aborted turn needs no cleanup of its own.
//!
//! All of it is best effort and none of it fails a turn. Every call goes
//! through [`commands::deliver`] or [`agent::send`] and their checks as the
//! turn's own connection, so one that was changed or turned off while the
//! bot is typing can take nothing down any more: a message stays then, while
//! an indicator, a status, a session, or a plan ends by itself.

use std::sync::Arc;
use std::time::Duration;

use crate::db::PgPool;
use tokio::runtime::Handle;
use tokio::sync::oneshot::{self, error::TryRecvError};
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep, sleep_until, timeout};

use super::{Connection, Incoming, Operation, Rules, commands, origin};
use crate::Fault;
use crate::channels::slack::agent::{self, Action};
use crate::channels::slack::stop::Listener;
#[cfg(test)]
use crate::channels::{discord, slack};

use plan::End;
use session::Stages;

mod plan;
pub(super) mod session;

/// A second of the times below, in milliseconds; tests pass it faster.
const SECOND: u64 = if cfg!(test) { 20 } else { 1000 };
/// Until Discord's indicator, which fades after ten seconds, is renewed and
/// until a status that may not have arrived is tried again.
pub(super) const RENEW: Duration = Duration::from_millis(7 * SECOND);
/// Until Slack's status, which it drops after two minutes, is renewed. A
/// session lasts longer, but another answer in its thread may have ended it.
const RENEW_STATUS: Duration = Duration::from_millis(90 * SECOND);
/// Until an answer gets a plan, the same in tests: theirs is quick, too.
pub(super) const PLAN: Duration = Duration::from_secs(1);
/// Between two tries to delete a message.
const PAUSE: Duration = Duration::from_millis(2 * SECOND);
/// Most tries to take something down.
const TRIES: usize = 3;
/// Longest an answer waits for a call about the indicator.
pub(super) const WAIT: Duration = Duration::from_secs(3);

/// What a turn is doing, as it really happens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// Reads the earlier messages.
    Context,
    /// The AI writes the answer, also again after a lookup.
    Answer,
    /// The AI looks at the messages again.
    Lookup,
    /// That lookup got nothing.
    LookupFailed,
    /// Reads what is new, for another answer.
    Refresh,
    /// Checks the finished answer.
    Check,
}

/// The indicator of one turn. Dropping it ends it, too.
pub(super) struct Typing(Option<Running>);

struct Running {
    /// Dropped to end the task.
    stop: oneshot::Sender<()>,
    task: JoinHandle<Shown>,
    spot: Arc<Spot>,
}

impl Typing {
    /// Shows nothing, as for a webhook event, which has no place for it.
    pub(super) fn none() -> Self {
        Self(None)
    }

    /// Starts typing where the answer to `m` in `thread` will be, if the
    /// rules ask for it. On Discord that thread must be there already.
    pub(super) fn start(
        pool: &PgPool,
        c: &Connection,
        m: &Incoming,
        rules: &Rules,
        thread: Option<&str>,
    ) -> Self {
        if !rules.typing {
            return Self::none();
        }
        let slack = c.config.provider == "slack";
        // A stream reaches its thread alone, and in a channel Slack asks for
        // the person's workspace.
        let streams = !rules.broadcast && (m.dm || m.team.is_some());
        let stages = (slack && thread.is_some() && origin(m).is_none())
            .then(|| Stages::new(&m.sender, m.team.as_deref(), streams));
        let spot = Arc::new(Spot {
            pool: pool.clone(),
            c: c.clone(),
            channel: m.room.clone(),
            dm: m.dm,
            thread: thread.map(str::to_owned),
            slack,
            stages,
            #[cfg(test)]
            api: if slack {
                slack::TEST_API.try_with(Clone::clone).ok()
            } else {
                discord::TEST_API.try_with(Clone::clone).ok()
            },
        });
        let (stop, stopped) = oneshot::channel();
        let task = tokio::spawn(show(Arc::clone(&spot), stopped));
        Self(Some(Running { stop, task, spot }))
    }

    /// Says what the turn does now.
    pub(super) fn step(&self, step: Step) {
        if let Some(Running { spot, .. }) = &self.0
            && let Some(stages) = &spot.stages
        {
            stages.step(step);
        }
    }

    /// Posts the answer `reply` in place of the indicator and returns its
    /// message ID. It is posted at most once: when Slack does not say
    /// whether the message it was to replace or complete has become the
    /// answer, only after that message is known to be gone. `None`, with
    /// nothing posted, if `stop` fired before a call that would post it; one
    /// under way is never cut short. A stream that Slack had closed by
    /// itself is no stop: the answer is a message of its own then.
    pub(super) async fn post(
        self,
        pool: &PgPool,
        c: &Connection,
        reply: &Operation,
        stop: Option<&Listener>,
    ) -> Result<Option<String>, Fault> {
        let Some(running) = self.0 else {
            return commands::deliver(pool, c, reply).await.map(Some);
        };
        let stopped = || stop.is_some_and(Listener::fired);
        let spot = Arc::clone(&running.spot);
        spot.end(End::Answered);
        let mut shown = running
            .stop()
            .await
            .unwrap_or_else(|| Shown::new(&spot, Left::Nothing));
        if stopped() {
            spot.end(End::Stopped);
            shown.clear().await;
            return Ok(None);
        }
        if let Left::Draft(draft) = &shown.left {
            let finish = Operation {
                op: "finish_draft".to_owned(),
                message: draft.clone(),
                ..reply.clone()
            };
            let finished = commands::deliver(pool, c, &finish).await;
            if finished.is_ok() {
                shown.keep();
                return finished.map(Some);
            }
            // Refused also for an answer that only a new message can show.
            let gone = shown.clear().await;
            if finished == Err(Fault::Unavailable) && !gone {
                return finished.map(Some);
            }
        } else if let Left::Plan(ts) = &shown.left {
            match spot.finish(ts, Some(&reply.text)).await {
                Ok(id) => {
                    shown.keep();
                    return Ok(Some(id));
                }
                // Slack had closed the stream and took nothing, or the
                // connection changed, which refuses the post below, too.
                Err(Fault::Conflict) => {
                    shown.left = Left::Session;
                    shown.clear().await;
                }
                Err(fault @ (Fault::Unavailable | Fault::Limited)) => {
                    let mut message = Shown::new(&spot, Left::Draft(ts.clone()));
                    if !message.clear().await {
                        spot.end(End::Failed);
                        shown.clear().await;
                        return Err(fault);
                    }
                    shown.left = Left::Session;
                }
                // The plan is still open, without the answer.
                Err(_) => {}
            }
        }
        // The calls above took time.
        if stopped() {
            spot.end(End::Stopped);
            shown.clear().await;
            return Ok(None);
        }
        let posted = commands::deliver(pool, c, reply).await;
        if posted.is_err() {
            spot.end(End::Failed);
        } else if matches!(shown.left, Left::Status) {
            // The answer cleared it.
            shown.keep();
        }
        shown.clear().await;
        posted.map(Some)
    }

    /// Stops typing without an answer.
    pub(super) async fn clear(self) {
        if let Some(running) = self.0
            && let Some(mut shown) = running.stop().await
        {
            shown.clear().await;
        }
    }

    /// [`Typing::clear`] for a turn that its asker stopped on Slack.
    pub(super) async fn cancelled(self) {
        if let Some(running) = &self.0 {
            running.spot.end(End::Stopped);
        }
        self.clear().await;
    }
}

impl Running {
    /// Ends the task and returns what it left. After [`WAIT`] it is left to
    /// finish by itself and to take down what it posted.
    async fn stop(self) -> Option<Shown> {
        drop(self.stop);
        timeout(WAIT, self.task).await.ok()?.ok()
    }
}

/// Where the indicator is.
struct Spot {
    pool: PgPool,
    c: Connection,
    channel: String,
    dm: bool,
    thread: Option<String>,
    slack: bool,
    /// Where an agent session is to be tried.
    stages: Option<Stages>,
    /// The loopback API of the test that started typing.
    #[cfg(test)]
    api: Option<url::Url>,
}

impl Spot {
    fn op(&self, op: &str) -> Operation {
        Operation {
            op: op.to_owned(),
            channel: self.channel.clone(),
            dm: self.dm,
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

    async fn agent(&self, action: Action<'_>) -> Result<String, Fault> {
        let thread = self.thread.as_deref().ok_or(Fault::Invalid)?;
        let sent = agent::send(&self.pool, &self.c, &self.channel, thread, self.dm, action);
        #[cfg(test)]
        if let Some(api) = self.api.clone() {
            return slack::TEST_API.scope(api, sent).await;
        }
        sent.await
    }

    /// [`Spot::agent`] for what may be sent twice, within [`WAIT`].
    async fn hurry(&self, action: Action<'_>) -> Result<String, Fault> {
        let sent = timeout(WAIT, self.agent(action)).await;
        sent.unwrap_or(Err(Fault::Unavailable))
    }

    /// Ends the plan `ts`, with the answer `text` if there is one.
    async fn finish(&self, ts: &str, text: Option<&str>) -> Result<String, Fault> {
        let chunks = match &self.stages {
            Some(stages) => stages.plan().closing(),
            None => Vec::new(),
        };
        let chunks = &chunks;
        self.agent(Action::Finish { ts, chunks, text }).await
    }

    fn end(&self, end: End) {
        if let Some(stages) = &self.stages {
            stages.plan().end(end);
        }
    }

    fn stopped(&self) -> bool {
        self.stages
            .as_ref()
            .is_some_and(|stages| stages.plan().stopped())
    }

    /// Whether `left` was certainly taken down.
    async fn undo(&self, left: Left) -> bool {
        let done = self.remove(&left).await;
        // A plan ends its session with it, unless Slack ended the plan.
        if matches!(left, Left::Plan(_)) && (!done || self.stopped()) {
            return self.remove(&Left::Session).await;
        }
        done
    }

    async fn remove(&self, left: &Left) -> bool {
        for _ in 0..TRIES {
            let removed = match left {
                Left::Nothing => return true,
                Left::Status => self.deliver(&self.op("stop_typing")).await,
                Left::Draft(id) => {
                    let discard = Operation {
                        message: id.clone(),
                        ..self.op("discard_draft")
                    };
                    self.deliver(&discard).await
                }
                Left::Session => self.agent(Action::Active).await,
                Left::Plan(ts) => self.finish(ts, None).await,
            };
            match removed {
                Ok(_) => return true,
                // A status ends by itself, and may be that of the next turn
                // by the time of another try.
                Err(Fault::Unavailable | Fault::Limited) if !matches!(left, Left::Status) => {
                    sleep(PAUSE).await;
                }
                Err(_) => break,
            }
        }
        tracing::warn!(connection = self.c.id, "channel typing not cleared");
        false
    }
}

/// What the indicator has in the chat.
enum Left {
    /// Nothing, or what ends by itself.
    Nothing,
    /// A Slack status.
    Status,
    /// A message with this ID to be replaced by the answer.
    Draft(String),
    /// A Slack agent session at work.
    Session,
    /// The same with a plan, an open stream with this ID.
    Plan(String),
}

/// Something that stays in the chat until it is taken down.
struct Shown {
    spot: Arc<Spot>,
    left: Left,
}

impl Shown {
    fn new(spot: &Arc<Spot>, left: Left) -> Self {
        Self {
            spot: Arc::clone(spot),
            left,
        }
    }

    fn keep(&mut self) {
        self.left = Left::Nothing;
    }

    /// Takes it down; whether that is certain within [`WAIT`]. It goes on
    /// after that.
    async fn clear(&mut self) -> bool {
        match self.undo() {
            Some(task) => matches!(timeout(WAIT, task).await, Ok(Ok(true))),
            None => false,
        }
    }

    /// Gives a plan up while the turn goes on in its session: deletes its
    /// message, or else ends it.
    async fn retire(&mut self) {
        let Left::Plan(ts) = std::mem::replace(&mut self.left, Left::Session) else {
            return;
        };
        if !Self::new(&self.spot, Left::Draft(ts.clone())).clear().await {
            self.spot.end(End::Moved);
            Self::new(&self.spot, Left::Plan(ts)).clear().await;
        }
    }

    fn undo(&mut self) -> Option<JoinHandle<bool>> {
        let left = std::mem::replace(&mut self.left, Left::Nothing);
        if matches!(left, Left::Nothing) {
            return None;
        }
        let spot = Arc::clone(&self.spot);
        // There is no runtime left when the engine stops.
        let runtime = Handle::try_current().ok()?;
        Some(runtime.spawn(async move { spot.undo(left).await }))
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        drop(self.undo());
    }
}

/// Shows typing at `spot` until `stop`; returns what is still there then.
async fn show(spot: Arc<Spot>, mut stop: oneshot::Receiver<()>) -> Shown {
    let mut shown = Shown::new(&spot, Left::Nothing);
    if let Some(stages) = &spot.stages {
        if let Some(followed) = session::follow(&spot, stages, &mut stop).await {
            return followed;
        }
        if stop.try_recv() != Err(TryRecvError::Empty) {
            return shown;
        }
    }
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
            if spot.slack {
                shown.left = Left::Status;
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
            // It takes the place of a status, too.
            Ok(id) => shown.left = Left::Draft(id),
            Err(fault) => {
                tracing::warn!(connection = spot.c.id, fault = %fault, "channel typing not shown");
            }
        }
    }
    let _ = stop.await;
    shown
}
