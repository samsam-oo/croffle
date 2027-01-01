//! The single app log and non-retriable interactive actions.
//!
//! Replay always reads the durable, visibility-filtered log. Wakeups only
//! prompt a read; losing one cannot lose an event. An accepted chat or
//! decision owns its queue place, connection permit and drain pass in a
//! detached task, not in its cancellable RPC waiter.

use std::collections::BTreeSet;
use std::sync::Arc;

use croffle_proto::v1;
use croffle_proto::v1::rpc_frame::Payload;
use tokio::sync::{Semaphore, broadcast, oneshot, watch};
use tokio::time::{self, Instant, MissedTickBehavior};

use super::{Outcome, POLL_INTERVAL, Replies};
use crate::Fault;
use crate::ai::ModelOverride;
use crate::auth::Kind;
use crate::chat;
use crate::http::AppState;
use crate::people::live::{Origin, Signal};
use crate::socket::{MAX_CHATS, MAX_DISPATCHES, release};

/// Work per invalidation batch, even if publishers keep filling the channel.
const MAX_CHANGE_BATCH: usize = 64;

/// Per-connection admission limits shared by all its RPC calls. The task,
/// not the waiter, holds each permit until the accepted work finishes.
#[derive(Clone)]
pub(super) struct Actions {
    chats: Arc<Semaphore>,
    dispatches: Arc<Semaphore>,
    delivered: Arc<watch::Sender<Checkpoint>>,
}

#[derive(Clone, Copy, Default)]
struct Checkpoint {
    generation: u64,
    /// None without a subscription; -1 while its initial replay starts.
    through: Option<i64>,
}

/// Dropping or replacing a subscription releases its action delivery waits.
struct Subscription {
    delivered: Arc<watch::Sender<Checkpoint>>,
    generation: u64,
}

impl Subscription {
    fn advance(&self, cursor: i64) {
        self.delivered.send_if_modified(|checkpoint| {
            if checkpoint.generation != self.generation
                || checkpoint.through.is_none_or(|through| through >= cursor)
            {
                return false;
            }
            checkpoint.through = Some(cursor);
            true
        });
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.delivered.send_if_modified(|checkpoint| {
            if checkpoint.generation != self.generation || checkpoint.through.is_none() {
                return false;
            }
            checkpoint.through = None;
            true
        });
    }
}

async fn delivered(checkpoints: &watch::Sender<Checkpoint>, state: &AppState) -> Result<(), Fault> {
    let progress = checkpoints.subscribe();
    let checkpoint = *progress.borrow();
    if checkpoint.through.is_none() {
        return Ok(());
    }
    let target = state.events.latest().await?;
    await_delivery(progress, checkpoint.generation, target).await;
    Ok(())
}

async fn await_delivery(mut progress: watch::Receiver<Checkpoint>, generation: u64, target: i64) {
    let _ = progress
        .wait_for(|current| {
            current.generation != generation
                || current.through.is_none_or(|through| through >= target)
        })
        .await;
}

impl Default for Actions {
    fn default() -> Self {
        Self {
            chats: Arc::new(Semaphore::new(MAX_CHATS)),
            dispatches: Arc::new(Semaphore::new(MAX_DISPATCHES)),
            delivered: Arc::new(watch::Sender::new(Checkpoint::default())),
        }
    }
}

impl Actions {
    fn subscription(&self) -> Subscription {
        let mut generation = 0;
        self.delivered.send_modify(|checkpoint| {
            checkpoint.generation += 1;
            checkpoint.through = Some(-1);
            generation = checkpoint.generation;
        });
        Subscription {
            delivered: self.delivered.clone(),
            generation,
        }
    }

    pub(super) async fn run(
        &self,
        state: &AppState,
        device: i64,
        payload: Payload,
    ) -> Result<(), Fault> {
        // Admission and queue placement happen before the first await, in
        // the order calls are received. Database completion or scheduling
        // the detached tasks must not reorder messages of the same chat.
        let finished = match payload {
            Payload::SendChat(send) => self.chat(state, device, send)?,
            Payload::Decide(decide) => self.decide(state, device, decide)?,
            _ => return Err(Fault::Invalid),
        };
        finished.await.map_err(|_| Fault::Unavailable)?
    }

    fn chat(
        &self,
        state: &AppState,
        device: i64,
        send: v1::SendChat,
    ) -> Result<oneshot::Receiver<Result<(), Fault>>, Fault> {
        let permit = self
            .chats
            .clone()
            .try_acquire_owned()
            .map_err(|_| Fault::Limited)?;
        let pass = state.chat.drain().interactive()?;
        let ticket = state.chat.queue(send.session_id)?;
        let state = state.clone();
        let checkpoints = self.delivered.clone();
        let (finished, waiting) = oneshot::channel();
        tokio::spawn(async move {
            let (_permit, _pass) = (permit, pass);
            let outcome = async {
                state.auth.check(device, Kind::Device).await?;
                let model = send
                    .model_override
                    .map(|chosen| {
                        ModelOverride::new(
                            &chosen.provider,
                            &chosen.model,
                            chosen.effort.as_deref(),
                            chosen.use_saved_model,
                            chosen.fast,
                            chosen.account_id,
                        )
                    })
                    .transpose()?;
                let message = chat::Message {
                    text: &send.text,
                    uploads: chat::Uploads {
                        images: &send.image_ids,
                        files: &send.file_ids,
                    },
                    reply_to: send.reply_to,
                    model: model.as_ref(),
                };
                match state
                    .chat
                    .send_message(ticket, device, message, &state.channels)
                    .await?
                {
                    Some(action) => release(&state, device, action, 0).await.map(drop),
                    None => Ok(()),
                }
            }
            .await;
            // Keep the drain pass until this connection's subscription has
            // flushed the events too, even if the action waiter was cancelled.
            let flushed = delivered(&checkpoints, &state).await;
            // Losing the waiter must never cancel or restart the turn.
            let _ = finished.send(outcome.and(flushed));
        });
        Ok(waiting)
    }

    fn decide(
        &self,
        state: &AppState,
        device: i64,
        decide: v1::Decide,
    ) -> Result<oneshot::Receiver<Result<(), Fault>>, Fault> {
        let permit = self
            .dispatches
            .clone()
            .try_acquire_owned()
            .map_err(|_| Fault::Limited)?;
        // Taken before recording approval, so an accepted node dispatch
        // cannot be stranded by a reloading engine sealing its drain.
        let pass = state.chat.drain().interactive()?;
        let state = state.clone();
        let checkpoints = self.delivered.clone();
        let (finished, waiting) = oneshot::channel();
        tokio::spawn(async move {
            let (_permit, _pass) = (permit, pass);
            let outcome = async {
                state.auth.check(device, Kind::Device).await?;
                match state
                    .chat
                    .decide(device, decide.approval_id, decide.approve)
                    .await?
                {
                    Some(action) => release(&state, device, action, decide.approval_id)
                        .await
                        .map(drop),
                    None => Ok(()),
                }
            }
            .await;
            let flushed = delivered(&checkpoints, &state).await;
            let _ = finished.send(outcome.and(flushed));
        });
        Ok(waiting)
    }
}

pub(super) async fn subscribe(
    state: &AppState,
    device: i64,
    subscribe: v1::RpcSubscribe,
    deadline: Instant,
    replies: &Replies,
    actions: &Actions,
) -> Outcome {
    let delivery = actions.subscription();
    // Subscribe before either snapshot so commits and resource changes
    // during catch-up remain observable after Subscribed.
    let mut wakes = state.events.subscribe();
    let mut changes = state.changes.subscribe();
    let mut signals = subscribe.rooms.then(|| state.live.subscribe());
    let mut cursor = subscribe.after;
    let mut browser = false;
    time::timeout_at(deadline, async {
        if cursor < 0 {
            return Err(Fault::Invalid.code());
        }
        check(state, device).await?;
        // Availability has no durable event source. Capture its baseline
        // before clients can read the roster after Subscribed.
        browser = state.nodes.default_browser().await;
        let target = state.events.latest().await.map_err(Fault::code)?;
        if cursor > target {
            return Err(Fault::Conflict.code());
        }
        if cursor == 0 && subscribe.recent {
            let (recent, through) = state
                .events
                .recent(subscribe.rooms)
                .await
                .map_err(Fault::code)?;
            check(state, device).await?;
            for event in recent {
                replies.send(Payload::Event(event)).await?;
            }
            cursor = through;
        }
        while cursor < target {
            page(
                state,
                device,
                &mut cursor,
                subscribe.rooms,
                replies,
                &delivery,
            )
            .await?;
        }
        // Every event's writer acknowledgement has completed before this
        // checkpoint. Hidden events may move through without being exposed.
        replies
            .send(Payload::Subscribed(v1::RpcSubscribed {
                through: cursor,
                ready: Some(v1::Ready {
                    device_id: device,
                    cursor,
                    chat_account_override: true,
                    chat_images: true,
                    chat_files: true,
                    chat_replies: true,
                    chat_branches: true,
                    // A page that did not ask would refuse the unknown field.
                    rooms: subscribe.rooms,
                }),
            }))
            .await
    })
    .await
    .map_err(|_| "timeout")??;
    probe(state, replies, cursor).await?;
    delivery.advance(cursor);

    let mut poll = time::interval(POLL_INTERVAL);
    poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
    poll.reset();
    let mut wake_open = true;
    let mut change_open = true;
    loop {
        let before = cursor;
        page(
            state,
            device,
            &mut cursor,
            subscribe.rooms,
            replies,
            &delivery,
        )
        .await?;
        // Check changes between pages too: a busy chat must not starve
        // resource invalidations indefinitely.
        if change_open {
            match changes.try_recv() {
                Ok(method) => changed(state, device, Ok(method), &mut changes, replies).await?,
                Err(broadcast::error::TryRecvError::Lagged(skipped)) => {
                    changed(
                        state,
                        device,
                        Err(broadcast::error::RecvError::Lagged(skipped)),
                        &mut changes,
                        replies,
                    )
                    .await?;
                }
                Err(broadcast::error::TryRecvError::Closed) => change_open = false,
                Err(broadcast::error::TryRecvError::Empty) => {}
            }
        }
        tokio::select! {
            wake = wakes.recv(), if wake_open => {
                if matches!(wake, Err(broadcast::error::RecvError::Closed)) {
                    wake_open = false;
                }
            }
            change = changes.recv(), if change_open => {
                if matches!(change, Err(broadcast::error::RecvError::Closed)) {
                    change_open = false;
                } else {
                    changed(state, device, change, &mut changes, replies).await?;
                }
            }
            heard = heard(&mut signals) => {
                match heard {
                    Ok((origin, signal)) => told(state, device, origin, signal, replies).await?,
                    // They are for the moment: what was missed is no use now.
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => signals = None,
                }
            }
            _ = poll.tick() => {
                let available = state.nodes.default_browser().await;
                if available != browser {
                    browser = available;
                    changed(
                        state,
                        device,
                        Ok(v1::RpcMethod::NodesList),
                        &mut changes,
                        replies,
                    )
                    .await?;
                }
            }
            // Continue paging immediately when needed, but still let the
            // poll and queued invalidations run during a sustained replay.
            _ = std::future::ready(()), if cursor != before => {}
        }
    }
}

type Signals = broadcast::Receiver<(Origin, Signal)>;

/// The next signal of any room, or never on a subscription without rooms.
async fn heard(
    signals: &mut Option<Signals>,
) -> Result<(Origin, Signal), broadcast::error::RecvError> {
    match signals {
        Some(signals) => signals.recv().await,
        None => std::future::pending().await,
    }
}

/// Passes `signal` on if the account sees its room, but not that its own user
/// types, which the page there knows.
async fn told(
    state: &AppState,
    device: i64,
    origin: Origin,
    signal: Signal,
    replies: &Replies,
) -> Result<(), &'static str> {
    if !shows(state, origin, &signal).await.map_err(Fault::code)? {
        return Ok(());
    }
    check(state, device).await?;
    let json = serde_json::to_string(&signal).map_err(|_| Fault::Unavailable.code())?;
    replies
        .send(Payload::RoomSignal(v1::RoomSignal { json }))
        .await
}

async fn shows(state: &AppState, origin: Origin, signal: &Signal) -> Result<bool, Fault> {
    let (room, author, own) = match signal {
        Signal::Typing { room, author } => (room, author, Some(false)),
        Signal::Read { room, author, .. } => (room, author, None),
        Signal::Part { room, author, .. }
        | Signal::Work { room, author, .. }
        | Signal::Gone { room, author, .. } => {
            if origin != Origin::Owner {
                return Ok(false);
            }
            (room, author, Some(true))
        }
    };
    // The copy that a bot answers from is no chat of its owner in private Ask.
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.people_rooms \
         WHERE id = $1 AND status = 'active' AND NOT direct_owner \
           AND ($2::boolean IS NULL OR (me = $3) = $2))",
    )
    .bind(room)
    .bind(own)
    .bind(author)
    .fetch_one(&state.pool)
    .await?)
}

async fn check(state: &AppState, device: i64) -> Result<(), &'static str> {
    state
        .auth
        .check(device, Kind::Device)
        .await
        .map_err(Fault::code)
}

async fn page(
    state: &AppState,
    device: i64,
    cursor: &mut i64,
    rooms: bool,
    replies: &Replies,
    delivery: &Subscription,
) -> Result<(), &'static str> {
    let (events, through) = state
        .events
        .visible(*cursor, rooms)
        .await
        .map_err(Fault::code)?;
    check(state, device).await?;
    let notifies = events.iter().any(|event| {
        matches!(
            event.kind.as_str(),
            "assistant" | "ask_requested" | "approval_requested" | "post"
        )
    });
    for event in events {
        replies.send(Payload::Event(event)).await?;
    }
    *cursor = through;
    if notifies {
        probe(state, replies, through).await?;
    }
    delivery.advance(through);
    Ok(())
}

async fn probe(state: &AppState, replies: &Replies, cursor: i64) -> Result<(), &'static str> {
    if state.notifications.is_configured() && cursor > 0 {
        replies.probe(cursor).await?;
    }
    Ok(())
}

async fn changed(
    state: &AppState,
    device: i64,
    first: Result<v1::RpcMethod, broadcast::error::RecvError>,
    changes: &mut broadcast::Receiver<v1::RpcMethod>,
    replies: &Replies,
) -> Result<(), &'static str> {
    let Some(methods) = change_batch(first, changes) else {
        return Ok(());
    };
    check(state, device).await?;
    replies
        .send(Payload::Changed(v1::RpcChanged { methods }))
        .await
}

fn change_batch(
    first: Result<v1::RpcMethod, broadcast::error::RecvError>,
    changes: &mut broadcast::Receiver<v1::RpcMethod>,
) -> Option<Vec<i32>> {
    let mut methods = BTreeSet::new();
    let mut resync = false;
    match first {
        Ok(method) => {
            methods.insert(method as i32);
        }
        Err(broadcast::error::RecvError::Lagged(_)) => resync = true,
        Err(broadcast::error::RecvError::Closed) => return None,
    }
    // A finite snapshot of queued signals bounds each batch even while
    // producers are publishing. Overflow means resync, never dropped data.
    for _ in 0..changes.len().min(MAX_CHANGE_BATCH) {
        match changes.try_recv() {
            Ok(method) => {
                methods.insert(method as i32);
            }
            Err(broadcast::error::TryRecvError::Lagged(_)) => resync = true,
            Err(broadcast::error::TryRecvError::Empty | broadcast::error::TryRecvError::Closed) => {
                break;
            }
        }
    }
    Some(if resync {
        Vec::new()
    } else {
        methods.into_iter().collect()
    })
}

#[cfg(test)]
mod tests {
    use futures_util::FutureExt;

    use super::*;

    #[test]
    fn action_delivery_waits_for_the_complete_writer_acknowledged_cursor() {
        let actions = Actions::default();
        let subscription = actions.subscription();
        let waiting = await_delivery(actions.delivered.subscribe(), subscription.generation, 9);
        let mut waiting = std::pin::pin!(waiting);
        assert!(waiting.as_mut().now_or_never().is_none());
        subscription.advance(8);
        assert!(waiting.as_mut().now_or_never().is_none());
        subscription.advance(9);
        assert_eq!(waiting.as_mut().now_or_never(), Some(()));
    }

    #[test]
    fn replacing_subscription_releases_old_waiters_without_acknowledging_new_delivery() {
        let actions = Actions::default();
        let old = actions.subscription();
        let waiting = await_delivery(actions.delivered.subscribe(), old.generation, 9);
        let mut waiting = std::pin::pin!(waiting);
        assert!(waiting.as_mut().now_or_never().is_none());
        let current = actions.subscription();
        assert_eq!(waiting.as_mut().now_or_never(), Some(()));

        let waiting = await_delivery(actions.delivered.subscribe(), current.generation, 9);
        let mut waiting = std::pin::pin!(waiting);
        drop(old);
        assert!(waiting.as_mut().now_or_never().is_none());
        current.advance(9);
        assert_eq!(waiting.as_mut().now_or_never(), Some(()));
    }

    #[test]
    fn disconnected_subscription_releases_action_delivery_waiters() {
        let actions = Actions::default();
        let subscription = actions.subscription();
        let waiting = await_delivery(actions.delivered.subscribe(), subscription.generation, 9);
        let mut waiting = std::pin::pin!(waiting);
        assert!(waiting.as_mut().now_or_never().is_none());
        drop(subscription);
        assert_eq!(waiting.as_mut().now_or_never(), Some(()));
    }

    #[test]
    fn resource_burst_coalesces_distinct_methods_without_losing_the_first() {
        let (send, mut receive) = broadcast::channel(8);
        send.send(v1::RpcMethod::NodesList).expect("receiver");
        send.send(v1::RpcMethod::BotsList).expect("receiver");
        send.send(v1::RpcMethod::NodesList).expect("receiver");
        let first = receive.try_recv().expect("first change");
        let batch = change_batch(Ok(first), &mut receive).expect("open stream");
        assert_eq!(
            batch,
            vec![
                v1::RpcMethod::BotsList as i32,
                v1::RpcMethod::NodesList as i32
            ]
        );
        assert!(matches!(
            receive.try_recv(),
            Err(broadcast::error::TryRecvError::Empty)
        ));
    }

    #[test]
    fn lagged_changes_require_full_resync_not_a_partial_method_list() {
        let (send, mut receive) = broadcast::channel(2);
        send.send(v1::RpcMethod::BotsList).expect("receiver");
        send.send(v1::RpcMethod::NodesList).expect("receiver");
        send.send(v1::RpcMethod::DevicesList).expect("receiver");
        let Err(broadcast::error::TryRecvError::Lagged(skipped)) = receive.try_recv() else {
            panic!("overflow must report lost changes");
        };
        assert_eq!(
            change_batch(
                Err(broadcast::error::RecvError::Lagged(skipped)),
                &mut receive
            ),
            Some(Vec::new())
        );
    }

    #[test]
    fn lag_while_coalescing_discards_an_otherwise_valid_partial_batch() {
        let (send, mut receive) = broadcast::channel(2);
        send.send(v1::RpcMethod::BotsList).expect("receiver");
        let first = receive.try_recv().expect("first change");
        send.send(v1::RpcMethod::NodesList).expect("receiver");
        send.send(v1::RpcMethod::DevicesList).expect("receiver");
        send.send(v1::RpcMethod::NodesList).expect("receiver");
        assert_eq!(change_batch(Ok(first), &mut receive), Some(Vec::new()));
    }
}
