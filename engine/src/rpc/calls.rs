//! Independently polled calls. Dropping a call drops its database futures,
//! partial upload and aggregate permit; no work is detached from a socket.

use croffle_proto::v1;
use croffle_proto::v1::rpc_frame::Payload;
use tokio::sync::{broadcast, mpsc};
use tokio::time::{self, Instant, MissedTickBehavior};

use super::{Outcome, POLL_INTERVAL, Replies};
use crate::Fault;
use crate::auth::Kind;
use crate::http::AppState;

pub(super) async fn run(
    state: AppState,
    device: i64,
    payload: Payload,
    deadline: Instant,
    replies: Replies,
    chunks: Option<mpsc::Receiver<v1::RpcChunk>>,
) -> Outcome {
    if let Payload::Subscribe(subscribe) = payload {
        return subscribe_events(&state, device, subscribe.after, deadline, &replies).await;
    }
    time::timeout_at(deadline, async {
        state.auth.check(device, Kind::Device).await?;
        let result = match payload {
            Payload::MarkRead(mark) => {
                crate::chat::read::rpc(&state, device, mark).await?;
                Payload::Ok(v1::RpcOk {})
            }
            Payload::ListFiles(list) => {
                Payload::Files(crate::files::rpc::list(&state, list).await?)
            }
            Payload::Download(download) => {
                Payload::Data(crate::files::rpc::download(&state, download).await?)
            }
            Payload::Upload(meta) => {
                let mut upload = crate::files::rpc::Upload::new(meta)?;
                let mut chunks = chunks.ok_or(Fault::Invalid)?;
                replies
                    .send(Payload::Credit(v1::RpcCredit { offset: 0 }))
                    .await
                    .map_err(|_| Fault::Unavailable)?;
                loop {
                    let chunk = chunks.recv().await.ok_or(Fault::Unavailable)?;
                    match upload.push(chunk)? {
                        Some(offset) => {
                            replies
                                .send(Payload::Credit(v1::RpcCredit { offset }))
                                .await
                                .map_err(|_| Fault::Unavailable)?;
                        }
                        None => break,
                    }
                }
                Payload::Uploaded(upload.finish(&state, device).await?)
            }
            _ => return Err(Fault::Invalid),
        };
        Ok(Some(result))
    })
    .await
    .map_err(|_| "timeout")?
    .map_err(Fault::code)
}

async fn subscribe_events(
    state: &AppState,
    device: i64,
    after: i64,
    deadline: Instant,
    replies: &Replies,
) -> Outcome {
    // Capture wakeups before looking at the durable log. Its ordered
    // commit cursors plus periodic cross-instance polling close both races.
    let mut wakes = state.events.subscribe();
    let mut cursor = after;
    time::timeout_at(deadline, async {
        if after < 0 {
            return Err(Fault::Invalid.code());
        }
        state
            .auth
            .check(device, Kind::Device)
            .await
            .map_err(Fault::code)?;
        let target = state.events.latest().await.map_err(Fault::code)?;
        if after > target {
            return Err(Fault::Conflict.code());
        }
        while cursor < target {
            page(state, device, &mut cursor, replies).await?;
        }
        replies
            .send(Payload::Subscribed(v1::RpcSubscribed { through: cursor }))
            .await
    })
    .await
    .map_err(|_| "timeout")??;

    let mut poll = time::interval(POLL_INTERVAL);
    poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
    poll.reset();
    let mut wake_open = true;
    loop {
        // A page can include commits beyond the initial target. All later
        // pages continue strictly after its through cursor, never replaying
        // an event, even after a lagged or coalesced wakeup.
        let before = cursor;
        page(state, device, &mut cursor, replies).await?;
        if cursor != before {
            continue;
        }
        tokio::select! {
            wake = wakes.recv(), if wake_open => {
                match wake {
                    Ok(()) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => wake_open = false,
                }
            }
            _ = poll.tick() => {}
        }
    }
}

async fn page(
    state: &AppState,
    device: i64,
    cursor: &mut i64,
    replies: &Replies,
) -> Result<(), &'static str> {
    state
        .auth
        .check(device, Kind::Device)
        .await
        .map_err(Fault::code)?;
    let (events, through) = state.events.visible(*cursor).await.map_err(Fault::code)?;
    for event in events {
        replies.send(Payload::Event(event)).await?;
    }
    *cursor = through;
    Ok(())
}
