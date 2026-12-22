//! Shared bots, sessions, chat turns, and approvals of risky node actions.
//!
//! An engine has one bot roster and one conversation: every active device
//! sees and may act on every bot, session, and pending approval. Each
//! operation checks the device against the database first and again before
//! anything is dispatched on its behalf. The conversation itself lives only
//! in the event log; this module stores the roster, per-session reply
//! leases, the running AI turn of each session, and approvals.
//!
//! Nothing here executes action text. A node action a user typed and the
//! risk classifier allows, or that an active device approved, is returned
//! as an [`Action`] for the caller to route to a node. A typed action the
//! classifier gates is decided by the answering bot's approval policy
//! ([`crate::settings::approvals`]) for its category, read when the message
//! is answered, or by [`Chat::with_approval_mode`] for a bot without a
//! stored policy: under [`ApprovalMode::Auto`], the default, it takes the
//! same route as an allowed one; only [`ApprovalMode::Manual`] makes it a
//! pending approval. A policy change never decides an approval already
//! pending. Channel posts and
//! reactions are the AI's tools, never the user's: a typed `/say` or
//! `/react` is plain chat for the AI.
//!
//! # AI turns
//!
//! Plain chat starts an AI turn, one per session at a time, or in a group
//! one concurrent batch of turns (see [Chats and groups](#chats-and-groups)).
//! Its events, all with the sending device as actor:
//!
//! - `user` with the message and `ai_started` with empty text, committed
//!   together with `sessions.ai_turn` set to the `ai_started` cursor, which
//!   names the turn; for a message whose `user` was stored before, while it
//!   waited (see [Queued messages](#queued-messages)), only `ai_started`
//!   with that `user` cursor as decimal text;
//! - `ai_fallback` (`codex:12`) whenever the adapter moves to the next
//!   account, before any output;
//! - `ai_delta` with the next piece of the reply, at most 16 KiB each,
//!   stored about every [`FLUSH_INTERVAL`], so every device sees the reply
//!   grow and a replay shows it again;
//! - `ai_boundary` right before a tool call runs, after the reply text
//!   before it is flushed, with the decimal offset in UTF-16 code units
//!   into the whole reply, text the guard still holds back included, at
//!   which the call came; only when the reply grew since the previous
//!   `ai_boundary`, so a call before any text or right after another call
//!   has none. A call refused before it logs anything leaves no tool event
//!   after its boundary, so the reply splits there only when a tool event
//!   follows before the next `ai_boundary` or the ending;
//! - tool events of [`tools::execute`] for each tool call;
//! - `ai_steered` once the adapter took a queued message into the running
//!   turn (see [Queued messages](#queued-messages)), after the reply text
//!   before it is flushed as before a tool call: `<user cursor>:<offset>`,
//!   both decimal, the cursor of the message's `user` event and the offset
//!   counted as an `ai_boundary`'s; it never moves an `ai_boundary`;
//! - exactly one ending, committed together with removing the turn from the
//!   session's live turns (clearing `ai_turn` for a lone turn): zero or
//!   more `assistant_part` and one `assistant` whose texts together are the
//!   whole reply, or `ai_cancelled` with empty text, or `ai_failed` with a
//!   [`Fault`] code.
//!
//! Streamed text passes [`guard::Stream`] before it is stored; before a tool
//! call, the last word it holds back is released with the text before the
//! call when [`guard::Stream::pause`] finds it safe. A turn ends
//! with `ai_failed` when it exceeds [`MAX_REPLY_BYTES`] (`limited`), runs
//! longer than [`MAX_TURN`] (`unavailable`), its text looks like a
//! credential (`invalid`), or its device is revoked (`unauthorized`);
//! nothing is truncated. A device asks to cancel with [`Chat::cancel`];
//! the turn checks for that and for revocation every [`CANCEL_POLL`] and
//! then drops the adapter, which kills the CLI. A cancellation recorded
//! before the ending wins over a finished reply. A turn left open by a
//! dropped run is failed with `unavailable`, together with every other turn
//! of its batch, when its session starts the next turn. A turn left open
//! because the engine stopped mid-turn is
//! failed on the next startup by [`recover`] with [`INTERRUPTED`], so it is
//! never mistaken for a provider failure; its tool calls are not repeated.
//! A development reload drains first (see [`Drain`]): replies, follow-ups,
//! and approvals finish before the engine restarts, and no automatic turn
//! starts meanwhile.
//!
//! # Queued messages
//!
//! Messages from sockets take their place in their session's [`Ticket`]
//! line as they arrive ([`Chat::queue`], at most [`MAX_QUEUED`] per
//! session) and are answered by [`Chat::send_queued`] one at a time, in
//! that order, instead of `Conflict`. Plain chat that arrives while an
//! earlier message of its session waits or runs is checked like any
//! message and stored at once as `user`, after the earlier message's own
//! up-front events; its turn later starts with `ai_started` whose text is
//! the decimal cursor of that `user` event, and no second `user`. A node
//! action stores nothing until its turn. The device is checked again when
//! the turn starts; a revoked device's queued message is dropped and its
//! `user` stays unanswered. Cancelling stops only the running turn. The
//! line lives in this process only: queued messages are lost, never
//! repeated, when the engine stops.
//!
//! Such a stored message right behind the running one in line, with
//! nothing else between them and sent while that one was first in line,
//! steers it instead when it is for exactly one bot that answers in one of
//! that message's own AI turns (never an automatic turn, a turn of
//! [`Chat::send`], or a group follow-up), from the same device, still
//! active, with an equal model override or none for both, and that turn is
//! not being cancelled. The message is offered to that turn's adapter
//! (`ai::steer`); one offer is open at a time, since the message behind
//! waits until it is answered. Taken, the turn stores
//! `ai_steered`, goes on, and the message leaves the line answered once
//! that is stored, with no `ai_started` of its own. Refused, or never
//! delivered because the turn ended first, it keeps its place and gets its
//! own turn as above. When it may have reached the CLI without an answer,
//! or the turn stopped before `ai_steered` was stored, it leaves the line,
//! is never offered or answered again, and its send fails with that fault.
//!
//! A turn whose run panics after `ai_started`, while streaming, running a
//! tool call, or storing its ending, ends with `ai_failed` (`unavailable`)
//! like any other failure: the run is dropped first, which kills the CLI,
//! and the ending is stored as above, so pending approvals expire, a
//! cancellation recorded meanwhile still wins, and the session's lease is
//! released. The panic message is never stored or logged; the log records
//! only that the turn panicked. A panic while storing that failure is not
//! caught.
//!
//! # Chats and groups
//!
//! A bot may have many direct chats (sessions); its primary one is the
//! session [`Chat::list`] names and messages of environment-linked channels
//! land in. A conversation of a channel connection has a session of its own
//! (`sessions.channel_only`), which is internal: to a device it is an
//! unknown session. A group chat is one session shared by 2 to 64 member
//! bots and led by its `sessions.bot_id`, with the same line and lease as
//! any session. A message addresses the members it starts by mentioning
//! (`@Name`, `@#<bot ID>`, or `@all` for every member, lead first), or else
//! its lead, as the `room` module describes; a mention in that prefix that
//! addresses no single member is `Invalid` before anything is stored. Each
//! turn's events carry its answering member as `bot_id`; the `user` event
//! carries the first addressed member and keeps the mentions.
//!
//! A message for one member is taken as that member's own bot would take it
//! in a direct chat: the text after the mentions is parsed as
//! a node action under that member's approval policy, an action and its
//! approval carry that text and the member, and a model override applies
//! to the member's turn.
//!
//! A message that addresses several members is answered by all of them at
//! once. It is plain chat for each of them: a node action in it, or a model
//! override, is `Invalid`, so that an action never runs once per member and
//! each member answers with its own saved model. Under the session's one
//! lease and line place, a single transaction stores the `user` event and
//! one `ai_started` per member, in mention order, each with the decimal
//! cursor of that `user` event as text. The first turn is
//! `sessions.ai_turn`, the others are `sessions.parallel_turns` in order;
//! one member never runs two turns of a session at once. The turns then run
//! concurrently, each with its own tool calls, approvals, deadline, and
//! ending; one turn's failure leaves the others running, and the message
//! is answered once every turn has ended. A turn that ends leaves the
//! batch, closing only its own pending approvals; when it was `ai_turn`,
//! the first remaining turn takes its place. `cancel_requested` belongs to
//! the whole batch: cancelling any of its turns stops all of them, and the
//! flag clears when the last one ends. Queued messages wait for the whole
//! batch.
//!
//! A member that alone answers a user's message may bring other members in
//! for it once: those it called with `/room call` ([`tools::Calls`], kept
//! by the running turn) and those its reply starts by asking, mentions
//! followed by a question as `room` describes, each once. Once its reply is
//! stored as a nonblank `assistant` without a cancellation, they start one
//! batch as above in the same lease, renewed for the new turns, and the
//! same line place, with the same device as actor and `ai_started` texts
//! naming the user's `user` event, and answer the user's text with their
//! usual models. They bring in nobody again, nor does a member answering
//! with others or in an automatic turn; a failed, cancelled, revoked, or
//! empty first reply brings in nobody, and any other reply text is just
//! text.
//!
//! # Titles
//!
//! The first `user` message of a chat created as "New chat", once stored,
//! has the engine's helper model name that chat in the background, as the
//! `title` module describes; no reply waits for it.
//!
//! # Automatic turns
//!
//! [`schedule`] runs reminders, scheduled prompts, bot messages, delegated
//! work and reports. Each turn names its cause by event cursor in
//! `ai_started`, never by adding a `user` event. A legacy notification-only
//! reminder still posts `reminder` without starting a turn.

use std::collections::VecDeque;
use std::panic::AssertUnwindSafe;
use std::pin::Pin;
use std::time::Duration;

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use croffle_proto::{MAX_CHAT_TEXT_BYTES, v1};
use futures_util::FutureExt;
use futures_util::future::join_all;
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Postgres, Transaction};
use tokio::sync::{mpsc, oneshot};
use tokio::time::{self, Instant, MissedTickBehavior};

use crate::Fault;
use crate::ai::tools::{self, Context};
use crate::ai::{Ai, ModelOverride, Piece, Steered, steer};
use crate::api;
use crate::auth::{Auth, Kind};
use crate::channels::Channels;
use crate::config::ApprovalMode;
use crate::events::{self, Events};
use crate::guard;
use crate::http::{self, AppState};
use crate::nodes::{Hub, ToolOutput};
use crate::risk;

mod drain;
pub(crate) mod handoff;
mod queue;
pub(crate) mod room;
pub mod schedule;
mod title;
pub(crate) mod tree;

pub use drain::{Drain, Pass};
pub use queue::{MAX_QUEUED, Ticket};
use queue::{Mark, Open, Queue, Slot, Target, Want};
use room::Responder;

const DEFAULT_BOT: &str = "croffle";
const MAX_NAME_CHARS: usize = 64;
const MAX_BOTS: i64 = 64;
const HAS_DEFAULT: &str = "SELECT EXISTS (SELECT 1 FROM croffle.bots WHERE is_default)";
/// Longest one AI turn may run, a minute past the adapter's own limit for
/// one account.
pub const MAX_TURN: Duration = Duration::from_secs(61 * 60);
/// The session lease outlives every turn, so a lease can only expire after
/// its turn has ended or its engine has died.
const LEASE: Duration = Duration::from_secs(65 * 60);
const _: () = assert!(LEASE.as_secs() > MAX_TURN.as_secs() + 60);
/// Interval of the cancel and revocation check of a running turn.
pub const CANCEL_POLL: Duration = Duration::from_millis(250);
/// Longest released reply text waits before it is stored as `ai_delta`.
pub const FLUSH_INTERVAL: Duration = Duration::from_millis(100);
/// Most reply text one turn may produce, in UTF-8 bytes.
pub const MAX_REPLY_BYTES: usize = 4 * 1024 * 1024;
/// Pieces buffered between the adapter and the turn.
const PIECE_QUEUE: usize = 32;
/// The `ai_failed` code [`recover`] stores for a turn that the engine
/// stopped in the middle of (restart, reload, crash, or stop), as opposed
/// to a [`Fault`] of the turn itself.
pub const INTERRUPTED: &str = "interrupted";

/// A bot and its session, as listed to every active device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Bot {
    pub id: i64,
    pub name: String,
    pub session_id: i64,
}

/// A node action that may be dispatched: allowed by the risk classifier or
/// the approval mode, or approved by an active device. `text` is the
/// original action text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    pub session_id: i64,
    pub bot_id: i64,
    pub text: String,
}

#[derive(Clone)]
pub struct Chat {
    pool: PgPool,
    events: Events,
    auth: Auth,
    ai: Ai,
    nodes: Hub,
    queue: Queue,
    drain: Drain,
    /// Mode of every category for a bot without a stored approval policy.
    approval_mode: ApprovalMode,
}

impl Chat {
    /// Chat in the default [`ApprovalMode::Auto`] for bots without a stored
    /// approval policy.
    pub fn new(pool: PgPool, events: Events, ai: Ai, nodes: Hub) -> Self {
        Self {
            auth: Auth::new(pool.clone()),
            pool,
            events,
            ai,
            nodes,
            queue: Queue::default(),
            drain: Drain::default(),
            approval_mode: ApprovalMode::default(),
        }
    }

    /// The drain gate every message and automatic turn passes; see
    /// [`Drain`].
    pub fn drain(&self) -> &Drain {
        &self.drain
    }

    /// The same chat, deciding new gated actions of chat and AI turns,
    /// scheduled ones included, by `mode` for every bot without a stored
    /// approval policy; a bot's stored policy always wins.
    #[must_use]
    pub fn with_approval_mode(self, mode: ApprovalMode) -> Self {
        Self {
            approval_mode: mode,
            ..self
        }
    }

    /// The mode of every category for a bot without a stored approval
    /// policy, as set by [`Chat::with_approval_mode`].
    pub(crate) fn approval_default(&self) -> ApprovalMode {
        self.approval_mode
    }

    /// Creates the default bot and its session unless they exist. Safe to
    /// call on every connection and from concurrent engines.
    pub async fn bootstrap(&self, device: i64) -> Result<(), Fault> {
        self.active(device).await?;
        let exists: bool = sqlx::query_scalar(HAS_DEFAULT)
            .fetch_one(&self.pool)
            .await?;
        if exists {
            return Ok(());
        }
        let mut tx = self.roster().await?;
        let exists: bool = sqlx::query_scalar(HAS_DEFAULT).fetch_one(&mut *tx).await?;
        if !exists {
            add_bot(&mut tx, device, DEFAULT_BOT, true).await?;
            self.commit(tx).await?;
        }
        Ok(())
    }

    /// Adds a bot with its session and returns the session ID. The name is
    /// trimmed and must be 1 to 64 characters without control characters.
    pub async fn create(&self, device: i64, name: &str) -> Result<i64, Fault> {
        let name = name.trim();
        let chars = name.chars().count();
        if chars == 0 || chars > MAX_NAME_CHARS || name.chars().any(char::is_control) {
            return Err(Fault::Invalid);
        }
        self.active(device).await?;
        let mut tx = self.roster().await?;
        let bots: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.bots")
            .fetch_one(&mut *tx)
            .await?;
        if bots >= MAX_BOTS {
            return Err(Fault::Limited);
        }
        let session = add_bot(&mut tx, device, name, false).await?;
        self.commit(tx).await?;
        Ok(session)
    }

    /// Every bot with its primary direct chat, oldest first.
    pub async fn list(&self, device: i64) -> Result<Vec<Bot>, Fault> {
        self.active(device).await?;
        let rows: Vec<(i64, String, i64)> = sqlx::query_as(
            "SELECT b.id, b.name, s.id FROM croffle.bots b \
             JOIN croffle.sessions s ON s.bot_id = b.id AND s.is_primary ORDER BY b.id",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(id, name, session_id)| Bot {
                id,
                name,
                session_id,
            })
            .collect())
    }

    /// The bot that owns `session`, a group's lead, for an active device.
    pub async fn session_bot(&self, device: i64, session: i64) -> Result<i64, Fault> {
        self.active(device).await?;
        sqlx::query_scalar("SELECT bot_id FROM croffle.sessions WHERE id = $1 AND NOT channel_only")
            .bind(session)
            .fetch_optional(&self.pool)
            .await?
            .ok_or(Fault::Invalid)
    }

    /// Records `text` from `device` in `session` and answers it, one turn
    /// or group batch per session at a time (`Conflict` while another
    /// runs).
    ///
    /// Plain chat runs an AI turn (see the module docs) and returns once its
    /// ending is stored; a failed, timed-out, or cancelled turn is `Ok`
    /// with its ending stored, a device revoked meanwhile `Unauthorized`.
    /// A node action the risk classifier allows is returned for dispatch,
    /// and so is a risky one the answering bot's approval policy sets to
    /// [`ApprovalMode::Auto`]; under [`ApprovalMode::Manual`] a risky one
    /// becomes a pending approval and returns `None`. Everything
    /// else, channel commands included, is chat for the AI, whose channel
    /// tools address the rooms `channels` links. `model` replaces the
    /// model, effort, or Fast mode of the bot's first step for this turn
    /// only, as the [`crate::ai`] module describes; it is never stored.
    ///
    /// In a group chat the addressed member, or without a leading mention
    /// the lead, answers (see the module docs),
    /// exactly as its own bot would in a direct chat; several members
    /// answer concurrently, and this returns once all of them ended. A
    /// leading `@` that addresses no single member is
    /// `Invalid`, and so is a node action or `model` in a message to
    /// several members.
    ///
    /// Credential-shaped text is `Invalid` and never stored.
    pub async fn send(
        &self,
        device: i64,
        session: i64,
        text: &str,
        model: Option<&ModelOverride>,
        channels: &Channels,
    ) -> Result<Option<Action>, Fault> {
        check_text(text)?;
        self.active(device).await?;
        let Responder {
            bots,
            command,
            unnamed,
        } = room::responder(&self.pool, session, text).await?;
        let request = parse(&bots, command, model)?;
        let lease = Lease::acquire(&self.pool, session, None).await?;
        let turn = Turn {
            device,
            session,
            bots,
            text,
            command,
            request,
            model,
            channels,
            unnamed,
            asked: None,
            recorded: None,
            slot: None,
            lease: lease.token,
        };
        let result = self.turn(turn).await;
        lease.release().await;
        result
    }

    /// The next place in `session`'s line for a message that arrives now,
    /// `Limited` while [`MAX_QUEUED`] messages of the session wait or run.
    /// Take it before anything runs in the background, so that messages
    /// keep their order.
    pub fn queue(&self, session: i64) -> Result<Ticket, Fault> {
        self.queue.take(session)
    }

    /// [`Chat::send`] for the message whose place is `ticket`: answered
    /// after every earlier message of its session instead of `Conflict`,
    /// as the module docs describe. `Conflict` only when the session's
    /// lease is held outside the line.
    pub async fn send_queued(
        &self,
        mut ticket: Ticket,
        device: i64,
        text: &str,
        model: Option<&ModelOverride>,
        channels: &Channels,
    ) -> Result<Option<Action>, Fault> {
        check_text(text)?;
        let session = ticket.session;
        let Responder {
            bots,
            command,
            unnamed,
        } = room::responder(&self.pool, session, text).await?;
        let request = parse(&bots, command, model)?;
        ticket.after_recorded().await;
        let behind = ticket.behind();
        let asked = if behind && request.is_none() {
            self.active(device).await?;
            let user = event("user", bots[0], session, 0, text);
            let user = self.events.append(device, user).await?.cursor;
            if unnamed {
                self.name_later(device, session, user, command);
            }
            Some(user)
        } else {
            None
        };
        if behind {
            ticket.recorded();
        }
        if let (Some(user), &[bot]) = (asked, bots.as_slice()) {
            let want = Want { device, bot, model };
            if self.steer(&mut ticket, want, user, text).await? {
                return Ok(None);
            }
        }
        ticket.after_turn().await;
        self.active(device).await?;
        let (recorded, slot) = ticket.into_parts();
        let lease = Lease::acquire(&self.pool, session, Some(slot)).await?;
        let turn = Turn {
            device,
            session,
            bots,
            text,
            command,
            request,
            model,
            channels,
            unnamed,
            asked,
            recorded,
            slot: lease.slot.as_ref(),
            lease: lease.token,
        };
        let result = self.turn(turn).await;
        lease.release().await;
        result
    }

    /// Offers the waiting plain chat message `text`, stored as the `user`
    /// event at cursor `user`, to the running turn of the message right
    /// before it in `ticket`'s line, once that turn takes `want`, as the
    /// module docs describe. `true` once the turn took it; `false` when the
    /// message waits for a turn of its own: no turn takes it, the turn is
    /// being cancelled, or it refused or never got the message. The fault
    /// when the message may have reached the CLI without an answer: it is
    /// never offered or answered again.
    async fn steer(
        &self,
        ticket: &mut Ticket,
        want: Want<'_>,
        user: i64,
        text: &str,
    ) -> Result<bool, Fault> {
        let Some(turn) = ticket.steerable(want).await else {
            return Ok(false);
        };
        self.active(want.device).await?;
        let running: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM croffle.sessions \
             WHERE id = $1 AND (ai_turn = $2 OR $2 = ANY (parallel_turns)) \
               AND NOT cancel_requested)",
        )
        .bind(ticket.session)
        .bind(turn)
        .fetch_one(&self.pool)
        .await?;
        if !running {
            return Ok(false);
        }
        let (input, outcome) = steer::Input::new(user, text);
        if ticket.offer(want, turn, input).is_err() {
            return Ok(false);
        }
        match outcome.await {
            Ok(answer) => answer,
            // Dropped before it was written to the CLI.
            Err(_) => Ok(false),
        }
    }

    async fn turn(&self, turn: Turn<'_>) -> Result<Option<Action>, Fault> {
        let Turn {
            device,
            session,
            bots,
            text,
            command,
            request,
            model,
            channels,
            unnamed,
            asked,
            recorded,
            slot,
            lease,
        } = turn;
        // Only a message to one bot carries a node action.
        let bot_id = bots[0];
        let fallback = self.approval_mode;
        let risky = match &request {
            Some(request) => request.gated(&self.pool, bot_id, fallback).await?,
            None => false,
        };
        let mut tx = self.pool.begin().await?;
        // Locks the session row before the event log, like every writer of
        // a turn's ending.
        close_open(&mut tx, session).await?;
        let approval_id = if risky {
            sqlx::query_scalar(
                "INSERT INTO croffle.approvals (session_id, requested_by, action) \
                 VALUES ($1, $2, $3) RETURNING id",
            )
            .bind(session)
            .bind(device)
            .bind(command)
            .fetch_one(&mut *tx)
            .await?
        } else {
            0
        };
        let user = match asked {
            Some(cursor) => cursor,
            None => {
                let user = event("user", bot_id, session, 0, text);
                events::append_in(&mut tx, device, user).await?.cursor
            }
        };
        if risky {
            let requested = event("approval_requested", bot_id, session, approval_id, command);
            events::append_in(&mut tx, device, requested).await?;
        }
        if request.is_none() {
            // Every turn of a batch names the message it answers.
            let cause = if bots.len() > 1 { Some(user) } else { asked };
            let turns = start_turns(&mut tx, device, &bots, session, cause).await?;
            self.commit(tx).await?;
            if unnamed && asked.is_none() {
                self.name_later(device, session, user, command);
            }
            let calls = tools::Calls::default();
            // Each turn checks the device before its adapter starts.
            let batch: Vec<Running<'_>> = bots
                .iter()
                .zip(turns)
                .map(|(&bot, turn)| Running {
                    device,
                    session,
                    bot,
                    turn,
                    prompt: text,
                    model,
                    channels,
                    calls: (bots.len() == 1).then_some(&calls),
                })
                .collect();
            let mut steering: Vec<Option<Steering>> = batch
                .iter()
                .map(|running| slot.map(|slot| Steering::open(slot, running)))
                .collect();
            drop(recorded);
            if let [running] = batch.as_slice() {
                if let Some(reply) = self.reply_with(running, steering.pop().flatten()).await? {
                    let called = calls.called();
                    self.follow_up(running, user, &reply, &called, lease)
                        .await?;
                }
                return Ok(None);
            }
            return self.replies(&batch, steering).await.map(|()| None);
        }
        self.commit(tx).await?;
        drop(recorded);
        if risky {
            return Ok(None);
        }

        // Everything below acts on the device's behalf.
        self.active(device).await?;
        Ok(Some(Action {
            session_id: session,
            bot_id,
            text: command.to_owned(),
        }))
    }

    /// The one follow-up of the group turn `first`, which alone answered
    /// the `user` message with `reply`: the other members that `reply` asks
    /// and those the turn `called` answer the same message in one batch of
    /// concurrent turns, by the same device, under the same lease `token`,
    /// renewed so that it outlives this batch too. Nothing starts after a
    /// blank reply or when the lease is lost, and they bring in nobody.
    async fn follow_up(
        &self,
        first: &Running<'_>,
        user: i64,
        reply: &str,
        called: &[i64],
        token: Option<i64>,
    ) -> Result<(), Fault> {
        if reply.trim().is_empty() {
            return Ok(());
        }
        let bots = room::brought_in(&self.pool, first.session, first.bot, reply, called).await?;
        if bots.is_empty() {
            return Ok(());
        }
        self.active(first.device).await?;
        let mut tx = self.pool.begin().await?;
        let renewed = sqlx::query(
            "UPDATE croffle.sessions SET lease_expires = now() + make_interval(secs => $3) \
             WHERE id = $1 AND lease = $2 AND lease_expires > now()",
        )
        .bind(first.session)
        .bind(token)
        .bind(LEASE.as_secs_f64())
        .execute(&mut *tx)
        .await?;
        if renewed.rows_affected() == 0 {
            return Ok(());
        }
        close_open(&mut tx, first.session).await?;
        let turns = start_turns(&mut tx, first.device, &bots, first.session, Some(user)).await?;
        self.commit(tx).await?;
        let batch: Vec<Running<'_>> = bots
            .iter()
            .zip(turns)
            .map(|(&bot, turn)| Running {
                bot,
                turn,
                model: None,
                calls: None,
                ..*first
            })
            .collect();
        self.replies(&batch, Vec::new()).await
    }

    /// Runs every turn of `batch` concurrently, each to its own ending,
    /// steered through the [`Steering`] at its index in `steering`, if any:
    /// one turn's failure, cancellation by its own checks, or panic leaves
    /// the others running. Returns once all ended, with the first error in
    /// batch order.
    async fn replies(
        &self,
        batch: &[Running<'_>],
        steering: Vec<Option<Steering>>,
    ) -> Result<(), Fault> {
        let steering = steering.into_iter().chain(std::iter::repeat_with(|| None));
        join_all(
            batch
                .iter()
                .zip(steering)
                .map(|(running, steering)| self.reply_with(running, steering)),
        )
        .await
        .into_iter()
        .try_for_each(|ended| ended.map(drop))
    }

    /// Runs the AI turn `running` and stores its ending, `unavailable` when
    /// the run panics; returns the reply when one was stored.
    async fn reply(&self, running: &Running<'_>) -> Result<Option<String>, Fault> {
        self.reply_with(running, None).await
    }

    /// [`Chat::reply`] for a turn that the next message in its line may
    /// steer through `steering` while it runs.
    async fn reply_with(
        &self,
        running: &Running<'_>,
        steering: Option<Steering>,
    ) -> Result<Option<String>, Fault> {
        // The whole run, the CLI included, is dropped once this returns.
        let caught = AssertUnwindSafe(self.respond(running, steering))
            .catch_unwind()
            .await;
        match caught {
            Ok(result) => return result,
            // The payload may quote reply text.
            Err(payload) => drop(payload),
        }
        tracing::error!(
            session = running.session,
            turn = running.turn,
            "ai turn panicked"
        );
        self.end(running, Ending::Failed(Fault::Unavailable)).await
    }

    /// Runs the AI turn `running` and stores its ending; returns the reply
    /// when one was stored.
    async fn respond(
        &self,
        running: &Running<'_>,
        steering: Option<Steering>,
    ) -> Result<Option<String>, Fault> {
        let mut reply = Reply::default();
        let (inbox, open) = steering
            .map(|steering| (steering.inbox, steering.open))
            .unzip();
        // Every future of the run, the CLI and its inbox included, is
        // dropped on return.
        let end = self.drive(running, &mut reply, inbox).await;
        // Nothing may be offered to the turn once its run is over.
        drop(open);
        let (ending, result) = match end {
            End::Done => (
                reply.finish().map_or_else(Ending::Failed, Ending::Reply),
                Ok(()),
            ),
            End::Failed(fault) => (Ending::Failed(fault), Ok(())),
            End::Cancelled => (Ending::Cancelled, Ok(())),
            End::Revoked => (
                Ending::Failed(Fault::Unauthorized),
                Err(Fault::Unauthorized),
            ),
        };
        let stored = self.end(running, ending).await?;
        result.map(|()| stored)
    }

    /// Runs the adapter for `running`, storing its streamed text in `reply`
    /// and as `ai_delta` events, executing its tool calls one at a time,
    /// each after its `ai_boundary`, and marking each message it took from
    /// `inbox` with `ai_steered`, until it finishes or the turn has to
    /// stop.
    async fn drive(
        &self,
        running: &Running<'_>,
        reply: &mut Reply,
        inbox: Option<steer::Inbox>,
    ) -> End {
        let (sender, mut pieces) = mpsc::channel(PIECE_QUEUE);
        let run = self.ai.run_interactive(
            &self.pool,
            running.bot,
            running.session,
            running.prompt,
            running.model,
            steer::Stream { tx: sender, inbox },
        );
        tokio::pin!(run);
        let deadline = time::sleep(MAX_TURN);
        tokio::pin!(deadline);
        // The first tick is immediate, so the device is checked before the
        // adapter is first polled.
        let mut poll = time::interval(CANCEL_POLL);
        poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut flush_at: Option<Instant> = None;
        // Each call with the reply offset at which it came.
        let mut queued: VecDeque<(String, Answer, usize)> = VecDeque::new();
        // What the turn's calls saw; it ends with the turn.
        let focus = tools::Focus::default();
        let mut call: Option<(ToolCall<'_>, Answer)> = None;
        let mut outcome: Option<Result<(), Fault>> = None;
        let mut open = true;
        loop {
            if !open && let Some(outcome) = outcome {
                return outcome.map_or_else(End::Failed, |()| End::Done);
            }
            // Calls queued after the adapter returned have nobody waiting.
            if call.is_none()
                && outcome.is_none()
                && let Some((action, answer, at)) = queued.pop_front()
            {
                if let Err(fault) = self.boundary(running, reply, at).await {
                    return End::Failed(fault);
                }
                call = Some((self.tool(running, &focus, action), answer));
            }
            tokio::select! {
                biased;
                () = &mut deadline => return End::Failed(Fault::Unavailable),
                _ = poll.tick() => match self.check(running).await {
                    Ok(None) => {}
                    Ok(Some(end)) => return end,
                    Err(fault) => return End::Failed(fault),
                },
                piece = pieces.recv(), if open => {
                    let stored = match piece {
                        None => {
                            open = false;
                            Ok(())
                        }
                        Some(Piece::Text(text)) => match reply.push(&text) {
                            Ok(()) if reply.unstored().len() >= MAX_CHAT_TEXT_BYTES => {
                                flush_at = None;
                                self.flush(running, reply).await
                            }
                            Ok(()) => {
                                if flush_at.is_none() && !reply.unstored().is_empty() {
                                    flush_at = Some(Instant::now() + FLUSH_INTERVAL);
                                }
                                Ok(())
                            }
                            Err(fault) => Err(fault),
                        },
                        Some(Piece::Fallback(next)) => {
                            flush_at = None;
                            self.fallback(running, reply, &next).await
                        }
                        Some(Piece::Steered(steered)) => {
                            flush_at = None;
                            self.steered(running, reply, steered).await
                        }
                        Some(Piece::Tool { action, reply: answer }) => {
                            // Text before a call is stored before its events,
                            // with the held last word when it is safe prose.
                            flush_at = None;
                            reply.pause();
                            queued.push_back((action, answer, reply.units));
                            self.flush(running, reply).await
                        }
                    };
                    if let Err(fault) = stored {
                        return End::Failed(fault);
                    }
                }
                done = async {
                    match call.as_mut() {
                        Some((future, _)) => future.await,
                        None => std::future::pending().await,
                    }
                }, if call.is_some() => {
                    if let Some((_, answer)) = call.take() {
                        // The adapter may have stopped waiting for it.
                        let _ = answer.send(done);
                    }
                }
                done = &mut run, if outcome.is_none() => outcome = Some(done),
                () = time::sleep_until(flush_at.unwrap_or_else(Instant::now)), if flush_at.is_some() => {
                    flush_at = None;
                    if let Err(fault) = self.flush(running, reply).await {
                        return End::Failed(fault);
                    }
                }
            }
        }
    }

    /// One tool call of `running`, executed through the approval gate.
    fn tool<'a>(
        &'a self,
        running: &'a Running<'_>,
        focus: &'a tools::Focus,
        action: String,
    ) -> ToolCall<'a> {
        Box::pin(async move {
            let context = Context {
                pool: &self.pool,
                events: &self.events,
                nodes: &self.nodes,
                channels: running.channels,
                device: running.device,
                session: running.session,
                bot: running.bot,
                turn: running.turn,
                approval_mode: self.approval_mode,
                calls: running.calls,
            };
            tools::execute(&context, focus, &action).await
        })
    }

    /// Whether `running` has to stop: its batch cancelled, its device
    /// revoked, or the turn no longer live in its session.
    async fn check(&self, running: &Running<'_>) -> Result<Option<End>, Fault> {
        let state: Option<(bool, bool)> = sqlx::query_as(
            "SELECT s.cancel_requested, EXISTS (\
                 SELECT 1 FROM croffle.devices d WHERE d.id = $3) \
             FROM croffle.sessions s \
             WHERE s.id = $1 AND (s.ai_turn = $2 OR $2 = ANY (s.parallel_turns))",
        )
        .bind(running.session)
        .bind(running.turn)
        .bind(running.device)
        .fetch_optional(&self.pool)
        .await?;
        Ok(match state {
            None => Some(End::Failed(Fault::Conflict)),
            Some((_, false)) => Some(End::Revoked),
            Some((true, true)) => Some(End::Cancelled),
            Some((false, true)) => None,
        })
    }

    /// Stores the reply text released since the last flush as `ai_delta`
    /// events.
    async fn flush(&self, running: &Running<'_>, reply: &mut Reply) -> Result<(), Fault> {
        let unstored = reply.unstored();
        if unstored.is_empty() {
            return Ok(());
        }
        let mut tx = self.pool.begin().await?;
        for chunk in chunks(unstored) {
            events::append_in(&mut tx, running.device, running.event("ai_delta", chunk)).await?;
        }
        self.commit(tx).await?;
        reply.stored = reply.text.len();
        Ok(())
    }

    /// Stores `ai_boundary` with the reply offset `at` before a tool call
    /// runs, unless the reply did not grow since the last one.
    async fn boundary(
        &self,
        running: &Running<'_>,
        reply: &mut Reply,
        at: usize,
    ) -> Result<(), Fault> {
        if at <= reply.marked {
            return Ok(());
        }
        let mut tx = self.pool.begin().await?;
        let offset = at.to_string();
        events::append_in(
            &mut tx,
            running.device,
            running.event("ai_boundary", &offset),
        )
        .await?;
        self.commit(tx).await?;
        reply.marked = at;
        Ok(())
    }

    /// Stores `ai_steered` once the adapter took the queued message of
    /// `steered` into the running turn: `<user>:<offset>`, the cursor of
    /// its `user` event and the offset counted as an `ai_boundary`'s, after
    /// the reply text before it is flushed, with the held last word when it
    /// is safe prose. Only then is the message accepted; dropped before,
    /// its outcome is unknown.
    async fn steered(
        &self,
        running: &Running<'_>,
        reply: &mut Reply,
        steered: Steered,
    ) -> Result<(), Fault> {
        reply.pause();
        self.flush(running, reply).await?;
        let mut tx = self.pool.begin().await?;
        let at = format!("{}:{}", steered.user(), reply.units);
        events::append_in(&mut tx, running.device, running.event("ai_steered", &at)).await?;
        self.commit(tx).await?;
        steered.accept();
        Ok(())
    }

    /// Records that the adapter moved to the account `next`.
    async fn fallback(
        &self,
        running: &Running<'_>,
        reply: &mut Reply,
        next: &str,
    ) -> Result<(), Fault> {
        self.flush(running, reply).await?;
        let mut tx = self.pool.begin().await?;
        events::append_in(&mut tx, running.device, running.event("ai_fallback", next)).await?;
        self.commit(tx).await
    }

    /// Stores the ending of `running`, closes its approvals left pending,
    /// and removes it from the session's live turns. A cancellation
    /// recorded meanwhile replaces any other ending. `Conflict` when the
    /// turn was already ended elsewhere. Returns the reply when one was
    /// stored.
    async fn end(&self, running: &Running<'_>, ending: Ending) -> Result<Option<String>, Fault> {
        // Events are checked again when stored; a reply whose cut parts
        // would fail that check fails as a whole instead.
        let ending = match ending {
            Ending::Reply(text) if chunks(&text).any(|chunk| guard::check(chunk).is_err()) => {
                Ending::Failed(Fault::Invalid)
            }
            ending => ending,
        };
        let mut tx = self.pool.begin().await?;
        let cancelled: bool = sqlx::query_scalar(
            "SELECT cancel_requested FROM croffle.sessions \
             WHERE id = $1 AND (ai_turn = $2 OR $2 = ANY (parallel_turns)) FOR UPDATE",
        )
        .bind(running.session)
        .bind(running.turn)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Fault::Conflict)?;
        leave(&mut tx, running.session, running.turn).await?;
        tools::expire(&mut tx, running.session, running.turn).await?;
        let ending = if cancelled { Ending::Cancelled } else { ending };
        let device = running.device;
        let mut stored = None;
        match ending {
            Ending::Reply(text) => {
                {
                    let mut parts = chunks(&text).peekable();
                    if parts.peek().is_none() {
                        events::append_in(&mut tx, device, running.event("assistant", "")).await?;
                    }
                    while let Some(part) = parts.next() {
                        let kind = if parts.peek().is_some() {
                            "assistant_part"
                        } else {
                            "assistant"
                        };
                        events::append_in(&mut tx, device, running.event(kind, part)).await?;
                    }
                }
                stored = Some(text);
            }
            Ending::Failed(fault) => {
                let failed = running.event("ai_failed", fault.code());
                events::append_in(&mut tx, device, failed).await?;
            }
            Ending::Cancelled => {
                events::append_in(&mut tx, device, running.event("ai_cancelled", "")).await?;
            }
        }
        self.commit(tx).await?;
        Ok(stored)
    }

    /// Asks the AI turn `turn` of `session` to stop, on behalf of any
    /// active device, and with it every other turn of its group batch. The
    /// turns stop within [`CANCEL_POLL`] and end with `ai_cancelled`;
    /// queued messages still follow. `Conflict` when that turn is no
    /// longer running, `Invalid` for an unknown session.
    pub async fn cancel(&self, device: i64, session: i64, turn: i64) -> Result<(), Fault> {
        if session <= 0 || turn <= 0 {
            return Err(Fault::Invalid);
        }
        self.active(device).await?;
        let cancelled = sqlx::query(
            "UPDATE croffle.sessions SET cancel_requested = true \
             WHERE id = $1 AND (ai_turn = $2 OR $2 = ANY (parallel_turns))",
        )
        .bind(session)
        .bind(turn)
        .execute(&self.pool)
        .await?;
        if cancelled.rows_affected() == 1 {
            return Ok(());
        }
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM croffle.sessions WHERE id = $1 AND NOT channel_only)",
        )
        .bind(session)
        .fetch_one(&self.pool)
        .await?;
        Err(if exists {
            Fault::Conflict
        } else {
            Fault::Invalid
        })
    }

    /// Approves or denies a pending approval on behalf of any active device.
    /// The first decision wins; later ones get `Conflict`. Returns the
    /// action to dispatch when a chat command is approved. The decision and
    /// the action belong to the bot that asked for the approval, in a group
    /// the answering member and never the lead in its place; an approval
    /// of a direct chat without that record belongs to the chat's bot.
    ///
    /// An approval of an AI tool call is decided only while its turn runs
    /// and its batch is not being cancelled, else `Conflict`; it returns
    /// `None`, because the waiting turn dispatches it.
    pub async fn decide(
        &self,
        device: i64,
        approval_id: i64,
        approve: bool,
    ) -> Result<Option<Action>, Fault> {
        if approval_id <= 0 {
            return Err(Fault::Invalid);
        }
        self.active(device).await?;
        let (state, kind) = if approve {
            ("approved", "approval_approved")
        } else {
            ("denied", "approval_denied")
        };
        let mut tx = self.pool.begin().await?;
        // The session row is locked first, as by the end of a turn, so its
        // turn cannot end between this check and the commit. The asking bot
        // is the one its `approval_requested` event names; without one,
        // only a direct chat's own bot, never a group's lead.
        let decided: Option<(i64, i64, String, bool)> = sqlx::query_as(
            "WITH s AS (\
                 SELECT ss.id, ss.ai_turn, ss.parallel_turns, ss.cancel_requested, \
                     COALESCE((\
                         SELECT e.bot_id FROM croffle.events e \
                         WHERE e.approval_id = pa.id AND e.session_id = pa.session_id \
                           AND e.kind = 'approval_requested' \
                         ORDER BY e.cursor LIMIT 1), \
                         CASE WHEN cardinality(ss.members) = 0 THEN ss.bot_id END) AS bot_id \
                 FROM croffle.sessions ss JOIN croffle.approvals pa ON pa.session_id = ss.id \
                 WHERE pa.id = $1 FOR SHARE OF ss) \
             UPDATE croffle.approvals a \
             SET state = $2, decided_by = $3, decided_at = now() \
             FROM s \
             WHERE a.id = $1 AND a.state = 'pending' AND s.id = a.session_id \
               AND s.bot_id IS NOT NULL \
               AND (a.ai_turn IS NULL OR (\
                   (a.ai_turn = s.ai_turn OR a.ai_turn = ANY (s.parallel_turns)) \
                   AND NOT s.cancel_requested)) \
             RETURNING a.session_id, s.bot_id, a.action, a.ai_turn IS NOT NULL",
        )
        .bind(approval_id)
        .bind(state)
        .bind(device)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((session_id, bot_id, text, ai)) = decided else {
            let exists: bool =
                sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM croffle.approvals WHERE id = $1)")
                    .bind(approval_id)
                    .fetch_one(&mut *tx)
                    .await?;
            return Err(if exists {
                Fault::Conflict
            } else {
                Fault::Invalid
            });
        };
        // The approval row stays locked until commit: a revocation that
        // landed after the first check still voids this decision.
        self.active(device).await?;
        let decision = event(kind, bot_id, session_id, approval_id, "");
        events::append_in(&mut tx, device, decision).await?;
        self.commit(tx).await?;
        Ok((approve && !ai).then_some(Action {
            session_id,
            bot_id,
            text,
        }))
    }

    async fn active(&self, device: i64) -> Result<(), Fault> {
        self.auth.check(device, Kind::Device).await
    }

    /// A transaction that holds the roster lock: roster changes run one at
    /// a time, while reads go on.
    async fn roster(&self) -> Result<Transaction<'static, Postgres>, Fault> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("LOCK TABLE croffle.bots IN SHARE ROW EXCLUSIVE MODE")
            .execute(&mut *tx)
            .await?;
        Ok(tx)
    }

    async fn commit(&self, tx: Transaction<'_, Postgres>) -> Result<(), Fault> {
        tx.commit().await?;
        self.events.notify();
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CancelRequest {
    session_id: i64,
    turn: i64,
}

#[derive(Serialize)]
struct Cancelled {
    ok: bool,
}

/// `POST /api/ai/cancel` `{"session_id":n,"turn":n}`: asks the running AI
/// turn named by the cursor of its `ai_started` event to stop, for an
/// active device, and answers `{"ok":true}`. A turn that already ended is
/// `conflict`.
pub(crate) async fn cancel(State(state): State<AppState>, request: Request) -> Response {
    let device = match api::device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let CancelRequest { session_id, turn } = match api::read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    match state.chat.cancel(device, session_id, turn).await {
        Ok(()) => api::respond(StatusCode::OK, &Cancelled { ok: true }),
        Err(fault) => http::fault(fault),
    }
}

/// Fails every AI turn left open by an engine that stopped, every turn of
/// a group batch included, with `ai_failed` [`INTERRUPTED`], and frees
/// every session lease. Call once on startup, before serving: it assumes
/// no other engine instance runs turns on the same database.
pub async fn recover(pool: &PgPool) -> Result<(), Fault> {
    let open: Vec<i64> =
        sqlx::query_scalar("SELECT id FROM croffle.sessions WHERE ai_turn IS NOT NULL ORDER BY id")
            .fetch_all(pool)
            .await?;
    for session in open {
        let mut tx = pool.begin().await?;
        fail_open(&mut tx, session, INTERRUPTED).await?;
        tx.commit().await?;
    }
    sqlx::query(
        "UPDATE croffle.sessions SET lease = NULL, lease_expires = NULL WHERE lease IS NOT NULL",
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Fails the AI turns `session` still has open, if any, as `unavailable`:
/// their run ended without storing an ending. Locks the session row for
/// the rest of `tx`; the caller notifies after commit.
async fn close_open(tx: &mut Transaction<'_, Postgres>, session: i64) -> Result<(), Fault> {
    fail_open(tx, session, Fault::Unavailable.code()).await
}

/// [`close_open`] with the `ai_failed` code `code`.
async fn fail_open(
    tx: &mut Transaction<'_, Postgres>,
    session: i64,
    code: &str,
) -> Result<(), Fault> {
    let open: Option<(Option<i64>, Vec<i64>)> = sqlx::query_as(
        "SELECT ai_turn, parallel_turns FROM croffle.sessions WHERE id = $1 FOR UPDATE",
    )
    .bind(session)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((Some(first), parallel)) = open else {
        return Ok(());
    };
    sqlx::query(
        "UPDATE croffle.sessions \
         SET ai_turn = NULL, parallel_turns = '{}', cancel_requested = false WHERE id = $1",
    )
    .bind(session)
    .execute(&mut **tx)
    .await?;
    for turn in std::iter::once(first).chain(parallel) {
        // The turn's own bot: in a group, the member that was answering.
        let (actor, bot): (i64, i64) =
            sqlx::query_as("SELECT actor_id, bot_id FROM croffle.events WHERE cursor = $1")
                .bind(turn)
                .fetch_one(&mut **tx)
                .await?;
        tools::expire(tx, session, turn).await?;
        let failed = event("ai_failed", bot, session, 0, code);
        events::append_in(tx, actor, failed).await?;
    }
    Ok(())
}

/// Removes the ending `turn` from the live turns of `session`, whose row
/// the caller locked: the first remaining turn of its batch takes the
/// place of `ai_turn`, and the batch's cancellation clears with its last
/// turn.
async fn leave(tx: &mut Transaction<'_, Postgres>, session: i64, turn: i64) -> Result<(), Fault> {
    // Every expression reads the row as it was before this update.
    sqlx::query(
        "UPDATE croffle.sessions SET \
             ai_turn = CASE WHEN ai_turn = $2 THEN parallel_turns[1] ELSE ai_turn END, \
             parallel_turns = CASE WHEN ai_turn = $2 THEN parallel_turns[2:] \
                 ELSE array_remove(parallel_turns, $2) END, \
             cancel_requested = cancel_requested AND cardinality(parallel_turns) > 0 \
         WHERE id = $1",
    )
    .bind(session)
    .bind(turn)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Retrieve the initiating message even if the provider lost its thread.
/// A queued turn names the exact earlier message, not necessarily the last
/// one before the turn; so does a group member's follow-up, whose message
/// carries the first member's `bot_id`. Automatic turns have no initiating
/// user message.
async fn original_request(
    tx: &mut Transaction<'_, Postgres>,
    session: i64,
    turn: i64,
) -> Result<Option<String>, Fault> {
    Ok(sqlx::query_scalar(
        "SELECT u.text FROM croffle.events t JOIN croffle.events u \
             ON u.session_id = t.session_id AND u.actor_id = t.actor_id \
         WHERE t.session_id = $1 AND t.cursor = $2 AND t.kind = 'ai_started' \
           AND u.kind = 'user' AND u.cursor < t.cursor \
           AND (t.text = '' OR t.text = u.cursor::text) \
         ORDER BY u.cursor DESC LIMIT 1",
    )
    .bind(session)
    .bind(turn)
    .fetch_optional(&mut **tx)
    .await?)
}

/// Stores `ai_started` of a new turn in `session` and makes it the
/// session's turn; returns its cursor. `cause` is the cursor of the event
/// the turn answers when stored earlier (a queued `user` or an automatic
/// trigger), stored as decimal text; `None` stores empty text, for the
/// `user` event just before it. The caller holds the session row lock and
/// closed every open turn.
async fn start_turn(
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    bot: i64,
    session: i64,
    cause: Option<i64>,
) -> Result<i64, Fault> {
    let turns = start_turns(tx, device, &[bot], session, cause).await?;
    Ok(turns[0])
}

/// [`start_turn`] for one batch: one turn for each of the distinct `bots`,
/// all with the same `cause`, in order; the first becomes the session's
/// `ai_turn` and the others its `parallel_turns`. Returns their cursors in
/// the same order.
async fn start_turns(
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    bots: &[i64],
    session: i64,
    cause: Option<i64>,
) -> Result<Vec<i64>, Fault> {
    let cause = cause.map(|cursor| cursor.to_string()).unwrap_or_default();
    let mut turns = Vec::with_capacity(bots.len());
    for &bot in bots {
        let started =
            events::append_in(tx, device, event("ai_started", bot, session, 0, &cause)).await?;
        turns.push(started.cursor);
    }
    sqlx::query(
        "UPDATE croffle.sessions \
         SET ai_turn = $2, parallel_turns = $3, cancel_requested = false WHERE id = $1",
    )
    .bind(session)
    .bind(turns[0])
    .bind(&turns[1..])
    .execute(&mut **tx)
    .await?;
    Ok(turns)
}

/// The node action `command` asks the addressed `bots` for. A message to
/// several bots is plain chat for each of them: a node action in it is
/// `Invalid`, so that it never runs once per bot, and so is `model`,
/// since each of them answers with its own saved model.
fn parse<'a>(
    bots: &[i64],
    command: &'a str,
    model: Option<&ModelOverride>,
) -> Result<Option<risk::Request<'a>>, Fault> {
    let request = risk::parse_node(command);
    if bots.len() > 1 && (request.is_some() || model.is_some()) {
        return Err(Fault::Invalid);
    }
    Ok(request)
}

/// Checks chat text before anything is stored: `Invalid` when empty, too
/// long, with NUL, or credential-shaped.
fn check_text(text: &str) -> Result<(), Fault> {
    if text.trim().is_empty() || text.len() > MAX_CHAT_TEXT_BYTES || text.contains('\0') {
        return Err(Fault::Invalid);
    }
    guard::check(text)
}

/// One chat message being answered, with its parsed node action, if any.
struct Turn<'a> {
    device: i64,
    session: i64,
    /// The distinct bots that answer, in order, never empty: the chat's
    /// bot, or a group's addressed members or else its lead. Several only
    /// for plain chat.
    bots: Vec<i64>,
    /// The message as stored and answered by the AI.
    text: &'a str,
    /// `text` without a group's leading mentions: what a node action and
    /// its approval carry.
    command: &'a str,
    request: Option<risk::Request<'a>>,
    model: Option<&'a ModelOverride>,
    channels: &'a Channels,
    /// Whether the chat still waited for an automatic title when the
    /// message arrived (module `title`).
    unnamed: bool,
    /// Cursor of the `user` event stored while the message waited.
    asked: Option<i64>,
    /// Dropped once the turn's first events are stored, so that the next
    /// queued message may store its own.
    recorded: Option<Mark>,
    /// The line place of a socket message, whose AI turns the next message
    /// in line may steer; `None` for any other message.
    slot: Option<&'a Slot>,
    /// Token of the session lease the turn runs under.
    lease: Option<i64>,
}

/// What lets the next socket message in line steer one running AI turn:
/// the turn's inbox, and its [`Target`] in the line until dropped.
struct Steering {
    inbox: steer::Inbox,
    open: Open,
}

impl Steering {
    /// Opens `running`, a turn of the socket message at `slot`.
    fn open(slot: &Slot, running: &Running<'_>) -> Self {
        let (sender, inbox) = steer::channel();
        let open = slot.open(Target {
            device: running.device,
            bot: running.bot,
            turn: running.turn,
            model: running.model.cloned(),
            sender,
        });
        Self { inbox, open }
    }
}

/// A running AI turn, named by the cursor of its `ai_started` event.
struct Running<'a> {
    device: i64,
    session: i64,
    bot: i64,
    turn: i64,
    prompt: &'a str,
    /// Model, effort, or Fast mode for this message instead of its first
    /// step's saved ones.
    model: Option<&'a ModelOverride>,
    /// Linked rooms the turn's channel tools address.
    channels: &'a Channels,
    /// Where `/room call` keeps whom the turn brings in; only for a turn
    /// that alone answers a user's message.
    calls: Option<&'a tools::Calls>,
}

impl Running<'_> {
    fn event(&self, kind: &str, text: &str) -> v1::Event {
        event(kind, self.bot, self.session, 0, text)
    }
}

/// Where a tool call's output goes back to the adapter.
type Answer = oneshot::Sender<Result<ToolOutput, Fault>>;

type ToolCall<'a> = Pin<Box<dyn Future<Output = Result<ToolOutput, Fault>> + Send + 'a>>;

/// Why the adapter of a turn stopped.
enum End {
    /// It finished without a fault.
    Done,
    Failed(Fault),
    Cancelled,
    Revoked,
}

/// The ending stored for a turn.
enum Ending {
    Reply(String),
    Failed(Fault),
    Cancelled,
}

/// Text of a running reply: what the guard released so far, and how much
/// of it is stored as `ai_delta`.
#[derive(Default)]
struct Reply {
    guard: guard::Stream,
    text: String,
    stored: usize,
    /// Bytes received from the adapter, released or held back.
    received: usize,
    /// The same text in UTF-16 code units, the offset an `ai_boundary`
    /// names.
    units: usize,
    /// Offset of the last stored `ai_boundary`.
    marked: usize,
}

impl Reply {
    /// Adds an adapter piece: `Limited` past [`MAX_REPLY_BYTES`], `Invalid`
    /// for credential-shaped text.
    fn push(&mut self, piece: &str) -> Result<(), Fault> {
        self.received = self.received.saturating_add(piece.len());
        if self.received > MAX_REPLY_BYTES {
            return Err(Fault::Limited);
        }
        let released = self.guard.push(piece)?;
        self.text.push_str(&released);
        self.units += piece.chars().map(char::len_utf16).sum::<usize>();
        Ok(())
    }

    /// Takes what the guard lets go of where the reply pauses, before a tool
    /// call.
    fn pause(&mut self) {
        self.text.push_str(&self.guard.pause());
    }

    fn unstored(&self) -> &str {
        &self.text[self.stored..]
    }

    /// The whole reply, once the guard released the rest.
    fn finish(self) -> Result<String, Fault> {
        let mut text = self.text;
        text.push_str(&self.guard.finish()?);
        Ok(text)
    }
}

/// `text` cut into event texts of at most [`MAX_CHAT_TEXT_BYTES`], each
/// after its last whitespace where there is one, so that no cut splits a
/// word.
fn chunks(mut text: &str) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        if text.is_empty() {
            return None;
        }
        let mut end = text.floor_char_boundary(MAX_CHAT_TEXT_BYTES);
        if end < text.len()
            && let Some((at, space)) = text[..end]
                .char_indices()
                .rev()
                .find(|(_, c)| c.is_whitespace())
        {
            end = at + space.len_utf8();
        }
        let (chunk, rest) = text.split_at(end);
        text = rest;
        Some(chunk)
    })
}

/// Inserts a bot, its session, and their events; returns the session ID.
async fn add_bot(
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    name: &str,
    default: bool,
) -> Result<i64, Fault> {
    let bot_id: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.bots (name, is_default, created_by) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(name)
    .bind(default.then_some(true))
    .bind(device)
    .fetch_one(&mut **tx)
    .await?;
    let session_id: i64 =
        sqlx::query_scalar("INSERT INTO croffle.sessions (bot_id) VALUES ($1) RETURNING id")
            .bind(bot_id)
            .fetch_one(&mut **tx)
            .await?;
    events::append_in(tx, device, event("bot", bot_id, 0, 0, name)).await?;
    events::append_in(tx, device, event("session", bot_id, session_id, 0, "")).await?;
    Ok(session_id)
}

fn event(kind: &str, bot_id: i64, session_id: i64, approval_id: i64, text: &str) -> v1::Event {
    v1::Event {
        kind: kind.to_owned(),
        bot_id,
        session_id,
        approval_id,
        text: text.to_owned(),
        ..v1::Event::default()
    }
}

/// Exclusive right to run one turn in a session. Released explicitly after
/// the turn, or in the background when the turn is cancelled; the queued
/// message's [`Slot`] goes only once the lease is free, so the next
/// message never finds it still taken.
struct Lease {
    pool: PgPool,
    session: i64,
    token: Option<i64>,
    slot: Option<Slot>,
}

impl Lease {
    async fn acquire(pool: &PgPool, session: i64, slot: Option<Slot>) -> Result<Self, Fault> {
        let taken: Option<i64> = sqlx::query_scalar(
            "UPDATE croffle.sessions \
             SET lease = nextval('croffle.session_leases'), \
                 lease_expires = now() + make_interval(secs => $2) \
             WHERE id = $1 AND (lease IS NULL OR lease_expires < now()) \
             RETURNING lease",
        )
        .bind(session)
        .bind(LEASE.as_secs_f64())
        .fetch_optional(pool)
        .await?;
        let Some(token) = taken else {
            let exists: bool =
                sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM croffle.sessions WHERE id = $1)")
                    .bind(session)
                    .fetch_one(pool)
                    .await?;
            return Err(if exists {
                Fault::Conflict
            } else {
                Fault::Invalid
            });
        };
        Ok(Self {
            pool: pool.clone(),
            session,
            token: Some(token),
            slot,
        })
    }

    async fn release(mut self) {
        if let Some(token) = self.token.take() {
            free(&self.pool, self.session, token).await;
        }
        drop(self.slot.take());
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        // Without a runtime the lease simply expires.
        if let (Some(token), Ok(runtime)) =
            (self.token.take(), tokio::runtime::Handle::try_current())
        {
            let (pool, session, slot) = (self.pool.clone(), self.session, self.slot.take());
            runtime.spawn(async move {
                free(&pool, session, token).await;
                drop(slot);
            });
        }
    }
}

async fn free(pool: &PgPool, session: i64, token: i64) {
    let freed = sqlx::query(
        "UPDATE croffle.sessions SET lease = NULL, lease_expires = NULL \
         WHERE id = $1 AND lease = $2",
    )
    .bind(session)
    .bind(token)
    .execute(pool)
    .await;
    // The conversion logs a failure's category; the lease then expires on
    // its own.
    let _ = freed.map_err(Fault::from);
}
