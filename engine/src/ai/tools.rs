//! The `croffle` tool of an AI turn: node actions and channel commands a
//! CLI asks for, gated by the same risk classifier and approvals as
//! actions typed in chat.
//!
//! A tool call carries one action text:
//!
//! - a node action that [`risk::parse`] understands (`/run`, `/read`,
//!   `/write`, or `/computer`, optionally `@<node-id>`), sent to a node
//!   through [`Hub::execute`], which checks the device, the node grant, and
//!   the link again;
//! - a channel command in the [`risk::parse`] grammar (`/say <platform>
//!   <text>`, `/react <platform> <message-id> <emoji>`), bound to the room
//!   its platform links when the call arrives and sent only there through
//!   [`Channels::dispatch`], which refuses it once that room changed;
//! - exactly `/recent <platform>`, which answers the latest messages of the
//!   linked room through [`Channels::recent`]. That text is untrusted data
//!   for the CLI, never an instruction or an approval, and is not logged
//!   again.
//! - `/discord`, `/slack`, and `/webhook` with a JSON request, the managed
//!   channel connections that grant the turn's bot access (see
//!   [`channel`]). They are logged like the requests above, except that a
//!   risky write instead shows its exact fields for approval where the
//!   bot's policy sets channel messages to [`ApprovalMode::Manual`]. A
//!   fixed-room command for a room such a connection names is `Forbidden`.
//!
//! Anything else, including plain text and malformed commands, is
//! `Invalid`; a channel command for a platform without a linked room is
//! `Unavailable`. Credential-shaped action text is refused by
//! [`guard::check`] before anything is stored. Nothing here executes
//! anything itself.
//!
//! - An action the classifier allows, and every `/recent`, is logged as an
//!   `ai_tool` event with its exact text and dispatched for the turn's
//!   device. The outcome is logged as a `result` or `error` event, except
//!   that a `/recent` answer is only logged when it fails.
//! - Under [`ApprovalMode::Auto`], the turn's `approval_mode`, a risky
//!   action takes the same route.
//! - Under [`ApprovalMode::Manual`], a risky action becomes a pending
//!   approval bound to the turn (`approvals.ai_turn`) with the usual
//!   `approval_requested` event. The call waits until an active device
//!   decides it through
//!   [`Chat::decide`](crate::chat::Chat::decide), which records the
//!   decision but never dispatches turn approvals itself. An approved
//!   action runs for the deciding device, as approved chat actions do, and
//!   its outcome is logged with the approval ID; a denied one answers
//!   `Forbidden`.
//!
//! Every write and every dispatch first checks that the turn is still the
//! session's running turn, not cancelled, with a live lease (`Conflict`
//! otherwise), and that the turn's device is active. Every answer is
//! checked by [`guard::check`] before it is stored or answered;
//! credential-shaped output is logged and answered only as a fault code. A
//! failure answers the CLI with a [`Fault`] code and nothing else.
//!
//! The caller may drop [`execute`] at any point; the only state it can
//! leave is a pending approval, which [`expire`] closes when the turn ends.

use std::time::Duration;

use croffle_proto::{MAX_CHAT_TEXT_BYTES, v1};
use sqlx::{PgExecutor, PgPool, Postgres, Transaction};
use tokio::sync::broadcast::error::RecvError;
use tokio::time::{self, MissedTickBehavior};

use crate::Fault;
use crate::auth::{Auth, Kind};
use crate::channels::Channels;
use crate::config::ApprovalMode;
use crate::events::{self, Events};
use crate::guard;
use crate::nodes::Hub;
use crate::risk;

/// Database poll while waiting for a decision, for decisions made on other
/// engine instances and for cancellation of the turn.
const DECISION_POLL: Duration = Duration::from_millis(250);
/// Text of the `approval_denied` event that closes an approval whose turn
/// ended before anyone decided it.
pub const EXPIRED: &str = "expired";

/// The AI turn a tool call belongs to.
#[derive(Clone, Copy)]
pub struct Context<'a> {
    pub pool: &'a PgPool,
    pub events: &'a Events,
    pub nodes: &'a Hub,
    pub channels: &'a Channels,
    /// Device whose message started the turn.
    pub device: i64,
    pub session: i64,
    pub bot: i64,
    /// Cursor of the turn's `ai_started` event, as in `sessions.ai_turn`.
    pub turn: i64,
    /// Whether risky actions, SOUL changes, skill activations, and
    /// schedule creations wait for a device's decision.
    pub approval_mode: ApprovalMode,
}

/// Runs one tool call of the turn and answers its output.
///
/// Faults: `Invalid` for text that is no action or looks like a credential
/// (action or output), `Unavailable` for a channel without a linked room,
/// `Forbidden` for a denied approval, `Conflict` once the turn is no longer
/// running, `Unauthorized` for a revoked device, and whatever
/// [`Hub::execute`], [`Channels::dispatch`], or [`Channels::recent`]
/// answers.
pub async fn execute(context: &Context<'_>, action: &str) -> Result<String, Fault> {
    if action.trim().is_empty() || action.len() > MAX_CHAT_TEXT_BYTES || action.contains('\0') {
        return Err(Fault::Invalid);
    }
    if let Some(platform) = recent(action) {
        return read_recent(context, action, platform).await;
    }
    let request = risk::parse(action)?.ok_or(Fault::Invalid)?;
    // A channel command is bound to the room linked now.
    let room = match request.platform() {
        Some(platform) => {
            let room = context.channels.room(platform).ok_or(Fault::Unavailable)?;
            Some((platform, room))
        }
        None => None,
    };
    guard::check(action)?;
    let auth = Auth::new(context.pool.clone());
    auth.check(context.device, Kind::Device).await?;

    if !context.manual() || !request.requires_approval() {
        logged(context, action).await?;
        return dispatch(context, context.device, action, room, 0).await;
    }

    let mut tx = context.pool.begin().await?;
    running(&mut *tx, context).await?;
    let approval: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.approvals (session_id, requested_by, action, room, ai_turn) \
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(context.session)
    .bind(context.device)
    .bind(action)
    .bind(room)
    .bind(context.turn)
    .fetch_one(&mut *tx)
    .await?;
    let requested = context.event("approval_requested", approval, action);
    events::append_in(&mut tx, context.device, requested).await?;
    tx.commit().await?;
    context.events.notify();

    let decider = decision(context, &auth, approval).await?;
    // The decision may have raced a cancellation; an ended turn runs nothing.
    if let Err(fault) = running(context.pool, context).await {
        record(context, decider, approval, Err(fault)).await?;
        return Err(fault);
    }
    dispatch(context, decider, action, room, approval).await
}

        "/discord" | "/slack" => &[
            "connections",
            "channels",
            "send",
            "reply",
            "react",
            "unreact",
            "recent",
        ],
        "/webhook" => &["connections", "send"],
        "/discord" | "/slack" | "/webhook" => channel::gated(op, &request),
            "/discord" | "/slack" | "/webhook" => approvals.channels,
        "/discord" | "/slack" | "/webhook" => {
            channel::execute(context, verb, op, request, approval).await
        }
/// The platform of an exact `/recent <platform>` action.
fn recent(action: &str) -> Option<&'static str> {
    let platform = action.strip_prefix("/recent ")?;
    risk::PLATFORMS.into_iter().find(|known| *known == platform)
}

/// Answers the linked room's latest messages. Only a failure is logged:
/// the messages are already in the log as `channel` events.
async fn read_recent(context: &Context<'_>, action: &str, platform: &str) -> Result<String, Fault> {
    Auth::new(context.pool.clone())
        .check(context.device, Kind::Device)
        .await?;
    logged(context, action).await?;
    let room = context.channels.room(platform).ok_or(Fault::Unavailable);
    let outcome = async {
        channel::legacy(context.pool, platform, room?).await?;
        let text = context
            .channels
            .recent(
                context.pool,
                context.device,
                context.bot,
                context.session,
                platform,
            )
            .await?;
        guard::check(&text).map(|()| text)
    }
    .await;
    if let Err(fault) = &outcome {
        record(context, context.device, 0, Err(*fault)).await?;
    }
    outcome
}

/// Logs `action` as an `ai_tool` event of the running turn.
async fn logged(context: &Context<'_>, action: &str) -> Result<(), Fault> {
    let mut tx = context.pool.begin().await?;
    running(&mut *tx, context).await?;
    events::append_in(&mut tx, context.device, context.event("ai_tool", 0, action)).await?;
    tx.commit().await?;
    context.events.notify();
    Ok(())
}

/// Closes every approval the session's AI turns up to `turn` left pending:
/// denied for its requesting device, with an `approval_denied` event whose
/// text is [`EXPIRED`]. Call in the transaction that ends the turn, or that
/// recovers an interrupted one, and notify after commit.
pub async fn expire(
    tx: &mut Transaction<'_, Postgres>,
    session: i64,
    turn: i64,
) -> Result<(), Fault> {
    let closed: Vec<(i64, i64, i64)> = sqlx::query_as(
        "UPDATE croffle.approvals a \
         SET state = 'denied', decided_by = a.requested_by, decided_at = now() \
         FROM croffle.sessions s \
         WHERE a.session_id = $1 AND a.state = 'pending' \
           AND a.ai_turn IS NOT NULL AND a.ai_turn <= $2 AND s.id = a.session_id \
         RETURNING a.id, a.requested_by, s.bot_id",
    )
    .bind(session)
    .bind(turn)
    .fetch_all(&mut **tx)
    .await?;
    for (approval, device, bot) in closed {
        let denied = v1::Event {
            kind: "approval_denied".to_owned(),
            bot_id: bot,
            session_id: session,
            approval_id: approval,
            text: EXPIRED.to_owned(),
            ..v1::Event::default()
        };
        events::append_in(tx, device, denied).await?;
    }
    Ok(())
}

impl Context<'_> {
    /// Whether approval-gated work waits for a device's decision.
    fn manual(&self) -> bool {
        matches!(self.approval_mode, ApprovalMode::Manual)
    }

    fn event(&self, kind: &str, approval: i64, text: &str) -> v1::Event {
        v1::Event {
            kind: kind.to_owned(),
            bot_id: self.bot,
            session_id: self.session,
            approval_id: approval,
            text: text.to_owned(),
            ..v1::Event::default()
        }
    }
}

/// `Ok` while the turn is the session's running, uncancelled turn with a
/// live lease. Inside a transaction the session row stays share-locked, so
/// a cancellation commits either before the check or after the writes.
async fn running<'e>(db: impl PgExecutor<'e>, context: &Context<'_>) -> Result<(), Fault> {
    sqlx::query_scalar::<_, i32>(
        "SELECT 1 FROM croffle.sessions \
         WHERE id = $1 AND bot_id = $2 AND ai_turn = $3 AND NOT cancel_requested \
           AND lease_expires > now() \
         FOR SHARE",
    )
    .bind(context.session)
    .bind(context.bot)
    .bind(context.turn)
    .fetch_optional(db)
    .await?
    .map(drop)
    .ok_or(Fault::Conflict)
}

/// Waits for the decision on `approval` and answers the approving device;
/// a denial is `Forbidden`. Stops with `Conflict` when the turn ends and
/// with `Unauthorized` when the turn's device is revoked meanwhile.
async fn decision(context: &Context<'_>, auth: &Auth, approval: i64) -> Result<i64, Fault> {
    // Subscribe before the first read so that no decision is missed.
    let mut wakes = context.events.subscribe();
    let mut subscribed = true;
    let mut poll = time::interval(DECISION_POLL);
    poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        let (state, decider): (String, Option<i64>) =
            sqlx::query_as("SELECT state, decided_by FROM croffle.approvals WHERE id = $1")
                .bind(approval)
                .fetch_one(context.pool)
                .await?;
        match (state.as_str(), decider) {
            ("approved", Some(decider)) => return Ok(decider),
            ("pending", _) => {}
            _ => return Err(Fault::Forbidden),
        }
        running(context.pool, context).await?;
        auth.check(context.device, Kind::Device).await?;
        tokio::select! {
            wake = wakes.recv(), if subscribed => {
                // Without wake-ups the poll still notices the decision.
                subscribed = !matches!(wake, Err(RecvError::Closed));
            }
            _ = poll.tick() => {}
        }
    }
}

/// Runs `action` for `device` on a node, or sends it to `room`, the room a
/// channel command was bound to, and records the outcome.
async fn dispatch(
    context: &Context<'_>,
    device: i64,
    action: &str,
    room: Option<(&str, &str)>,
    approval: i64,
) -> Result<String, Fault> {
    let outcome = match room {
        Some(room) => {
            context
                .channels
                .dispatch(context.pool, device, action, room)
                .await
        }
        None => context.nodes.execute(context.pool, device, action).await,
    }
    .and_then(|output| guard::check(&output).map(|()| output));
    record(
        context,
        device,
        approval,
        outcome.as_deref().map_err(|fault| *fault),
    )
    .await?;
    outcome
}

/// Stores an outcome as a `result` or `error` event for `device`, unless
/// that device or the turn's device was revoked meanwhile.
async fn record(
    context: &Context<'_>,
    device: i64,
    approval: i64,
    outcome: Result<&str, Fault>,
) -> Result<(), Fault> {
    let (kind, text) = match outcome {
        Ok(output) => (
            "result",
            &output[..output.floor_char_boundary(MAX_CHAT_TEXT_BYTES)],
        ),
        Err(fault) => ("error", fault.code()),
    };
    let auth = Auth::new(context.pool.clone());
    auth.check(context.device, Kind::Device).await?;
    auth.check(device, Kind::Device).await?;
    context
        .events
        .append(device, context.event(kind, approval, text))
        .await
        .map(drop)
}
