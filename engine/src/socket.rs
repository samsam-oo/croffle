//! Shared transport limits and approved node-action dispatch.
//!
//! App authentication, live events and chat actions use [`crate::rpc`].
//! This module has no legacy WebSocket endpoint; node and media transports
//! retain the shared limits and their existing wire subprotocol where needed.

use std::time::Duration;

use croffle_proto::MAX_CHAT_TEXT_BYTES;
use croffle_proto::v1;

use crate::Fault;
use crate::auth::Kind;
use crate::chat::Action;
use crate::guard;
use crate::http::AppState;

/// The envelope subprotocol retained by transports that use `croffle.v1`.
pub const PROTOCOL: &str = "croffle.v1";
/// Time a client has to send its authentication frame.
pub const AUTH_TIMEOUT: Duration = Duration::from_secs(10);
/// Interval of the database poll and device check on an idle connection.
pub const POLL_INTERVAL: Duration = Duration::from_secs(2);
/// Time one outgoing frame may take before a stalled client is dropped.
pub const SEND_TIMEOUT: Duration = Duration::from_secs(10);
/// Approved actions one connection may have running at once.
pub const MAX_DISPATCHES: usize = 4;
/// Chat messages one connection may have waiting or running at once.
pub const MAX_CHATS: usize = 8;

/// Runs `action` on a node open to its bot for `device` and records the
/// outcome as a `result` event, or the failure as an `error` event with its
/// code. The device is checked before dispatch and again before anything is
/// stored, so a revoked device releases and records nothing. Returns the
/// outcome once stored, its output exactly as in the event; the outer fault
/// is one that kept it from being released or stored.
pub(crate) async fn release(
    state: &AppState,
    device: i64,
    action: Action,
    approval_id: i64,
) -> Result<Result<String, Fault>, Fault> {
    state.auth.check(device, Kind::Device).await?;
    // A direct command releases its chat lease before dispatch, as does
    // an approval waiting for its device. The chat may since have retired.
    if !state.events.shows(action.session_id).await? {
        return Err(Fault::Invalid);
    }
    let outcome = state
        .nodes
        .execute(&state.pool, device, action.bot_id, &action.text)
        .await;
    let failed = outcome.as_ref().err().copied();
    let (kind, text) = match outcome {
        Ok(output) => {
            // Withheld before the cut, which could hide a credential's shape.
            let mut output = guard::withhold(output);
            output.truncate(output.floor_char_boundary(MAX_CHAT_TEXT_BYTES));
            ("result", output)
        }
        Err(fault) => ("error", fault.code().to_owned()),
    };
    state.auth.check(device, Kind::Device).await?;
    let stored = state
        .events
        .append(
            device,
            v1::Event {
                kind: kind.to_owned(),
                bot_id: action.bot_id,
                session_id: action.session_id,
                approval_id,
                text,
                ..v1::Event::default()
            },
        )
        .await?;
    Ok(failed.map_or(Ok(stored.text), Err))
}
