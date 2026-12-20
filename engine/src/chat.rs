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
//! as an [`Action`] for the caller to route to a node. In the default
//! [`ApprovalMode::Auto`] a typed action the classifier gates takes the
//! same route as an allowed one; only [`ApprovalMode::Manual`] makes it a
//! pending approval. Channel posts and
//! reactions are the AI's tools, never the user's: a typed `/say` or
//! `/react` is plain chat for the AI.
//!
//! # AI turns
//!
//! Plain chat starts an AI turn, one per session at a time. Its events, all
//! with the sending device as actor:
//!
//! - `user` with the message and `ai_started` with empty text, committed
//!   together with `sessions.ai_turn` set to the `ai_started` cursor, which
//!   names the turn;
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
//! - exactly one ending, committed together with clearing `ai_turn`: zero or
//!   more `assistant_part` and one `assistant` whose texts together are the
//!   whole reply, or `ai_cancelled` with empty text, or `ai_failed` with a
//!   [`Fault`] code.
//!
//! Streamed text passes [`guard::Stream`] before it is stored. A turn ends
//! with `ai_failed` when it exceeds [`MAX_REPLY_BYTES`] (`limited`), runs
//! longer than [`MAX_TURN`] (`unavailable`), its text looks like a
//! credential (`invalid`), or its device is revoked (`unauthorized`);
//! nothing is truncated. A device asks to cancel with [`Chat::cancel`];
//! the turn checks for that and for revocation every [`CANCEL_POLL`] and
//! then drops the adapter, which kills the CLI. A cancellation recorded
//! before the ending wins over a finished reply. A turn left open by a
//! dropped run is failed with `unavailable` when its session starts the
//! next turn. A turn left open because the engine stopped mid-turn is
//! failed on the next startup by [`recover`] with [`INTERRUPTED`], so it is
//! never mistaken for a provider failure; its tool calls are not repeated.
//! A development reload drains first (see [`Drain`]): replies, follow-ups,
//! and approvals finish before the engine restarts, and no automatic turn
//! starts meanwhile.

use std::collections::VecDeque;
use std::pin::Pin;
use std::time::Duration;

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use croffle_proto::{MAX_CHAT_TEXT_BYTES, v1};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Postgres, Transaction};
use tokio::sync::{mpsc, oneshot};
use tokio::time::{self, Instant, MissedTickBehavior};

use crate::Fault;
use crate::ai::tools::{self, Context};
use crate::ai::{Ai, Piece};
use crate::api;
use crate::auth::{Auth, Kind};
use crate::channels::Channels;
use crate::config::ApprovalMode;
use crate::events::{self, Events};
use crate::guard;
use crate::http::{self, AppState};
use crate::nodes::Hub;
use crate::risk;

mod drain;
pub use drain::{Drain, Pass};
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
    drain: Drain,
    approval_mode: ApprovalMode,
}

impl Chat {
    /// Chat in the default [`ApprovalMode::Auto`].
    pub fn new(pool: PgPool, events: Events, ai: Ai, nodes: Hub) -> Self {
        Self {
            auth: Auth::new(pool.clone()),
            pool,
            events,
            ai,
            nodes,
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
    /// scheduled ones included, by `mode`.
    #[must_use]
    pub fn with_approval_mode(self, mode: ApprovalMode) -> Self {
        Self {
            approval_mode: mode,
            ..self
        }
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

    /// The bot that owns `session`, for an active device.
    pub async fn session_bot(&self, device: i64, session: i64) -> Result<i64, Fault> {
        self.active(device).await?;
        sqlx::query_scalar("SELECT bot_id FROM croffle.sessions WHERE id = $1")
            .bind(session)
            .fetch_optional(&self.pool)
            .await?
            .ok_or(Fault::Invalid)
    }

    /// Records `text` from `device` in `session` and answers it, one turn
    /// per session at a time (`Conflict` while another turn runs).
    ///
    /// Plain chat runs an AI turn (see the module docs) and returns once its
    /// ending is stored; a failed, timed-out, or cancelled turn is `Ok`
    /// with its ending stored, a device revoked meanwhile `Unauthorized`.
    /// A node action the risk classifier allows is returned for dispatch,
    /// and so is a risky one in [`ApprovalMode::Auto`]; in
    /// [`ApprovalMode::Manual`] a risky one becomes a pending approval and
    /// returns `None`. Everything
    /// else, channel commands included, is chat for the AI, whose channel
    /// tools address the rooms `channels` links.
    ///
    /// Credential-shaped text is `Invalid` and never stored.
    pub async fn send(
        &self,
        device: i64,
        session: i64,
        text: &str,
        channels: &Channels,
    ) -> Result<Option<Action>, Fault> {
        if text.trim().is_empty() || text.len() > MAX_CHAT_TEXT_BYTES || text.contains('\0') {
            return Err(Fault::Invalid);
        }
        guard::check(text)?;
        self.active(device).await?;
        let request = risk::parse_node(text);
        let lease = Lease::acquire(&self.pool, session).await?;
        let turn = Turn {
            device,
            session,
            bot_id: lease.bot_id,
            text,
            request,
            channels,
        };
        let result = self.turn(turn).await;
        lease.release().await;
        result
    }

    async fn turn(&self, turn: Turn<'_>) -> Result<Option<Action>, Fault> {
        let Turn {
            device,
            session,
            bot_id,
            text,
            request,
            channels,
        } = turn;
        let risky = self.approval_mode == ApprovalMode::Manual
            && request
                .as_ref()
                .is_some_and(risk::Request::requires_approval);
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
            .bind(text)
            .fetch_one(&mut *tx)
            .await?
        } else {
            0
        };
        events::append_in(&mut tx, device, event("user", bot_id, session, 0, text)).await?;
        if risky {
            let requested = event("approval_requested", bot_id, session, approval_id, text);
            events::append_in(&mut tx, device, requested).await?;
        }
        if request.is_none() {
            let started = event("ai_started", bot_id, session, 0, "");
            let started = events::append_in(&mut tx, device, started).await?;
            sqlx::query(
                "UPDATE croffle.sessions SET ai_turn = $2, cancel_requested = false WHERE id = $1",
            )
            .bind(session)
            .bind(started.cursor)
            .execute(&mut *tx)
            .await?;
            self.commit(tx).await?;
            // The turn checks the device before the adapter starts.
            let running = Running {
                device,
                session,
                bot: bot_id,
                turn: started.cursor,
                prompt: text,
                channels,
            };
            return self.reply(&running).await.map(|()| None);
        }
        self.commit(tx).await?;
        if risky {
            return Ok(None);
        }

        // Everything below acts on the device's behalf.
        self.active(device).await?;
        Ok(Some(Action {
            session_id: session,
            bot_id,
            text: text.to_owned(),
        }))
    }

    /// Runs the AI turn `running` and stores its ending.
    async fn reply(&self, running: &Running<'_>) -> Result<(), Fault> {
        let mut reply = Reply::default();
        // Every future of the run, the CLI included, is dropped on return.
        let end = self.drive(running, &mut reply).await;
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
        self.end(running, ending).await?;
        result
    }

    /// Runs the adapter for `running`, storing its streamed text in `reply`
    /// and as `ai_delta` events and executing its tool calls one at a time,
    /// each after its `ai_boundary`, until it finishes or the turn has to
    /// stop.
    async fn drive(&self, running: &Running<'_>, reply: &mut Reply) -> End {
        let (sender, mut pieces) = mpsc::channel(PIECE_QUEUE);
        let run = self.ai.run(
            &self.pool,
            running.bot,
            running.session,
            running.prompt,
            sender,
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
                call = Some((self.tool(running, action), answer));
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
                        Some(Piece::Tool { action, reply: answer }) => {
                            // Text before a call is stored before its events.
                            flush_at = None;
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
    fn tool<'a>(&'a self, running: &'a Running<'_>, action: String) -> ToolCall<'a> {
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
            };
            tools::execute(&context, &action).await
        })
    }

    /// Whether `running` has to stop: cancelled, its device revoked, or the
    /// turn no longer its session's.
    async fn check(&self, running: &Running<'_>) -> Result<Option<End>, Fault> {
        let state: Option<(bool, bool)> = sqlx::query_as(
            "SELECT s.cancel_requested, EXISTS (\
                 SELECT 1 FROM croffle.devices d WHERE d.id = $3 AND d.revoked_at IS NULL) \
             FROM croffle.sessions s WHERE s.id = $1 AND s.ai_turn = $2",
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
    /// and clears the session's turn. A cancellation recorded meanwhile
    /// replaces any other ending. `Conflict` when the turn was already
    /// ended elsewhere.
    async fn end(&self, running: &Running<'_>, ending: Ending) -> Result<(), Fault> {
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
             WHERE id = $1 AND ai_turn = $2 FOR UPDATE",
        )
        .bind(running.session)
        .bind(running.turn)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Fault::Conflict)?;
        tools::expire(&mut tx, running.session, running.turn).await?;
        let ending = if cancelled { Ending::Cancelled } else { ending };
        let device = running.device;
        match ending {
            Ending::Reply(text) => {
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
            Ending::Failed(fault) => {
                let failed = running.event("ai_failed", fault.code());
                events::append_in(&mut tx, device, failed).await?;
            }
            Ending::Cancelled => {
                events::append_in(&mut tx, device, running.event("ai_cancelled", "")).await?;
            }
        }
        sqlx::query(
            "UPDATE croffle.sessions SET ai_turn = NULL, cancel_requested = false WHERE id = $1",
        )
        .bind(running.session)
        .execute(&mut *tx)
        .await?;
        self.commit(tx).await
    }

    /// Asks the AI turn `turn` of `session` to stop, on behalf of any
    /// active device. The turn stops within [`CANCEL_POLL`] and ends with
    /// `ai_cancelled`. `Conflict` when that turn is no longer running,
    /// `Invalid` for an unknown session.
    pub async fn cancel(&self, device: i64, session: i64, turn: i64) -> Result<(), Fault> {
        if session <= 0 || turn <= 0 {
            return Err(Fault::Invalid);
        }
        self.active(device).await?;
        let cancelled = sqlx::query(
            "UPDATE croffle.sessions SET cancel_requested = true WHERE id = $1 AND ai_turn = $2",
        )
        .bind(session)
        .bind(turn)
        .execute(&self.pool)
        .await?;
        if cancelled.rows_affected() == 1 {
            return Ok(());
        }
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM croffle.sessions WHERE id = $1)")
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
    /// action to dispatch when a chat command is approved.
    ///
    /// An approval of an AI tool call is decided only while its turn runs
    /// and is not being cancelled, else `Conflict`; it returns `None`,
    /// because the waiting turn dispatches it.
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
        // turn cannot end between this check and the commit.
        let decided: Option<(i64, i64, String, bool)> = sqlx::query_as(
            "WITH s AS (\
                 SELECT ss.id, ss.bot_id, ss.ai_turn, ss.cancel_requested \
                 FROM croffle.sessions ss JOIN croffle.approvals pa ON pa.session_id = ss.id \
                 WHERE pa.id = $1 FOR SHARE OF ss) \
             UPDATE croffle.approvals a \
             SET state = $2, decided_by = $3, decided_at = now() \
             FROM s \
             WHERE a.id = $1 AND a.state = 'pending' AND s.id = a.session_id \
               AND (a.ai_turn IS NULL OR (a.ai_turn = s.ai_turn AND NOT s.cancel_requested)) \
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

/// Fails every AI turn left open by an engine that stopped, with
/// `ai_failed` [`INTERRUPTED`], and frees every session lease. Call once on
/// startup, before serving: it assumes no other engine instance runs turns
/// on the same database.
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

/// Fails the AI turn `session` still has open, if any, as `unavailable`:
/// its run ended without storing an ending. Locks the session row for the
/// rest of `tx`; the caller notifies after commit.
async fn close_open(tx: &mut Transaction<'_, Postgres>, session: i64) -> Result<(), Fault> {
    fail_open(tx, session, Fault::Unavailable.code()).await
}

/// [`close_open`] with the `ai_failed` code `code`.
async fn fail_open(
    tx: &mut Transaction<'_, Postgres>,
    session: i64,
    code: &str,
) -> Result<(), Fault> {
    let open: Option<(Option<i64>, i64)> =
        sqlx::query_as("SELECT ai_turn, bot_id FROM croffle.sessions WHERE id = $1 FOR UPDATE")
            .bind(session)
            .fetch_optional(&mut **tx)
            .await?;
    let Some((Some(turn), bot)) = open else {
        return Ok(());
    };
    let actor: i64 = sqlx::query_scalar("SELECT actor_id FROM croffle.events WHERE cursor = $1")
        .bind(turn)
        .fetch_one(&mut **tx)
        .await?;
    tools::expire(tx, session, turn).await?;
    let failed = event("ai_failed", bot, session, 0, code);
    events::append_in(tx, actor, failed).await?;
    sqlx::query(
        "UPDATE croffle.sessions SET ai_turn = NULL, cancel_requested = false WHERE id = $1",
    )
    .bind(session)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// One chat message being answered, with its parsed node action, if any.
struct Turn<'a> {
    device: i64,
    session: i64,
    bot_id: i64,
    text: &'a str,
    request: Option<risk::Request<'a>>,
    channels: &'a Channels,
}

/// A running AI turn, named by the cursor of its `ai_started` event.
struct Running<'a> {
    device: i64,
    session: i64,
    bot: i64,
    turn: i64,
    prompt: &'a str,
    /// Linked rooms the turn's channel tools address.
    channels: &'a Channels,
}

impl Running<'_> {
    fn event(&self, kind: &str, text: &str) -> v1::Event {
        event(kind, self.bot, self.session, 0, text)
    }
}

/// Where a tool call's output goes back to the adapter.
type Answer = oneshot::Sender<Result<String, Fault>>;

type ToolCall<'a> = Pin<Box<dyn Future<Output = Result<String, Fault>> + Send + 'a>>;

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
/// the turn, or in the background when the turn is cancelled.
struct Lease {
    pool: PgPool,
    session: i64,
    bot_id: i64,
    token: Option<i64>,
}

impl Lease {
    async fn acquire(pool: &PgPool, session: i64) -> Result<Self, Fault> {
        let taken: Option<(i64, i64)> = sqlx::query_as(
            "UPDATE croffle.sessions \
             SET lease = nextval('croffle.session_leases'), \
                 lease_expires = now() + make_interval(secs => $2) \
             WHERE id = $1 AND (lease IS NULL OR lease_expires < now()) \
             RETURNING bot_id, lease",
        )
        .bind(session)
        .bind(LEASE.as_secs_f64())
        .fetch_optional(pool)
        .await?;
        let Some((bot_id, token)) = taken else {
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
            bot_id,
            token: Some(token),
        })
    }

    async fn release(mut self) {
        if let Some(token) = self.token.take() {
            free(&self.pool, self.session, token).await;
        }
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        // Without a runtime the lease simply expires.
        if let (Some(token), Ok(runtime)) =
            (self.token.take(), tokio::runtime::Handle::try_current())
        {
            let (pool, session) = (self.pool.clone(), self.session);
            runtime.spawn(async move { free(&pool, session, token).await });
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
