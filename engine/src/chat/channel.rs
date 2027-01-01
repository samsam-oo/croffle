//! Leased AI turns for connected channel conversations.
//!
//! One that no person started, but another bot or a webhook, may start and
//! send as much as any other. What it reaches outside may answer with the
//! next message or delivery, a loop no chain of turns shows
//! ([`chain`](super::chain)). So a connection starts at most
//! [`MAX_AUTOMATIC`] of them in any hour (`croffle.channel_automatic_turns`,
//! migration 0148), counted where the turn starts, and each begins a chain of
//! its own for what it starts here.

use sqlx::{Postgres, Transaction};

use crate::Fault;
use crate::ai::draw::Drawn;
use crate::ai::tools::{self, Call, Context, Drawing, Focus};
use crate::auth::Kind;
use crate::auth::lock_devices;
use crate::chat::chain::{self, Step};
use crate::chat::runaway::Limits;
use crate::chat::{self, Lease, event, leave};
use crate::events;
use crate::http::AppState;

/// Most turns that one connection starts for bots and webhooks in any hour.
pub(crate) const MAX_AUTOMATIC: i64 = 60;

/// An AI turn in a hidden, channel-only session.
///
/// This owns the normal session lease and turn marker, so approval decisions
/// and tool calls use the same machinery as app chat without putting channel
/// prompts or outputs in the app event stream.
pub(crate) struct Turn {
    pool: crate::db::PgPool,
    ai: crate::ai::Ai,
    events: crate::events::Events,
    nodes: crate::nodes::Hub,
    channels: crate::channels::Channels,
    device: i64,
    bot: i64,
    session: i64,
    turn: i64,
    approval_mode: crate::config::ApprovalMode,
    /// Identical command failures in a row that end the turn, where nobody
    /// watches it.
    repeat_stop: Option<u32>,
    lease: Option<Lease>,
}

impl Turn {
    /// Validate the sponsor and start a leased turn in the bot's channel-only
    /// session. A session belonging to another bot or a visible app chat is
    /// rejected, and one that has a turn is a `Conflict`. `automatic` is the
    /// connection when no person asked for the turn: `Limited` once that has
    /// started [`MAX_AUTOMATIC`] such turns within the hour.
    pub(crate) async fn start(
        state: &AppState,
        device: i64,
        bot: i64,
        session: i64,
        automatic: Option<&str>,
    ) -> Result<Self, Fault> {
        state.auth.check(device, Kind::Device).await?;
        let lease = Lease::acquire(&state.pool, session, None).await?;
        let started = async {
            let mut tx = state.pool.begin().await?;
            if let Some(connection) = automatic {
                admit(&mut tx, connection).await?;
            }
            let row: Option<(i64, bool)> = sqlx::query_as(
                "SELECT bot_id, channel_only FROM croffle.sessions WHERE id = $1 FOR UPDATE",
            )
            .bind(session)
            .fetch_optional(&mut *tx)
            .await?;
            if row != Some((bot, true)) {
                return Err(Fault::Invalid);
            }
            // A prior process may have died after starting a turn. The lease
            // is only available once that process's lease expires.
            chat::close_open(&mut tx, session).await?;
            let turn = chat::start_turn(&mut tx, device, bot, session, None).await?;
            if let Some(connection) = automatic {
                chain::started(&mut tx, turn, None, Step::Next).await?;
                sqlx::query(
                    "INSERT INTO croffle.channel_automatic_turns (turn, connection_id) \
                     VALUES ($1, $2)",
                )
                .bind(turn)
                .bind(connection)
                .execute(&mut *tx)
                .await?;
            }
            state.auth.check(device, Kind::Device).await?;
            tx.commit().await?;
            state.events.notify();
            Ok(turn)
        }
        .await;
        match started {
            Ok(turn) => Ok(Self {
                pool: state.pool.clone(),
                ai: state.ai.clone(),
                events: state.events.clone(),
                nodes: state.nodes.clone(),
                channels: state.channels.clone(),
                device,
                bot,
                session,
                turn,
                approval_mode: state.chat.approval_default(),
                repeat_stop: automatic.and(state.chat.repeat_stop),
                lease: Some(lease),
            }),
            Err(error) => {
                lease.release().await;
                Err(error)
            }
        }
    }

    /// Tool context for `call` of this turn. It deliberately carries no
    /// chat-call collection and has no app-chat message content.
    pub(crate) fn context<'a>(&'a self, call: &'a Call) -> Context<'a> {
        Context {
            pool: &self.pool,
            ai: &self.ai,
            events: &self.events,
            nodes: &self.nodes,
            channels: &self.channels,
            device: self.device,
            session: self.session,
            bot: self.bot,
            turn: self.turn,
            approval_mode: self.approval_mode,
            calls: None,
            question_cursor: None,
            reaction_room: None,
            call: Some(call),
        }
    }

    /// What the turn's calls share, for all of them.
    pub(crate) fn focus(&self) -> Focus {
        Focus::guarding(self.repeat_stop)
    }

    /// Confirm that the device remains active and this turn is still the
    /// live, uncancelled turn of its session.
    pub(crate) async fn check(&self) -> Result<(), Fault> {
        let live: Option<(bool, bool)> = sqlx::query_as(
            "SELECT s.cancel_requested, EXISTS (SELECT 1 FROM croffle.devices d WHERE d.id = $3) \
             FROM croffle.sessions s \
             WHERE s.id = $1 AND (s.ai_turn = $2 OR $2 = ANY (s.parallel_turns))",
        )
        .bind(self.session)
        .bind(self.turn)
        .bind(self.device)
        .fetch_optional(&self.pool)
        .await?;
        match live {
            Some((false, true)) => Ok(()),
            Some((_, false)) => Err(Fault::Unauthorized),
            Some((true, _)) => Err(Fault::Conflict),
            None => Err(Fault::Conflict),
        }
    }

    /// Logs a web operation the CLI has already run as `label` with its
    /// `outcome`, like the turn's tool calls. Fails once the turn has to stop.
    pub(crate) async fn web(&self, label: &str, outcome: Result<(), Fault>) -> Result<(), Fault> {
        let logged = |kind, text| event(kind, self.bot, self.session, 0, text);
        let ending = match outcome {
            Ok(()) => logged("result", "ok"),
            Err(fault) => logged("error", fault.code()),
        };
        let mut tx = self.live().await?;
        events::append_in(&mut tx, self.device, logged("ai_tool", label)).await?;
        events::append_in(&mut tx, self.device, ending).await?;
        tx.commit().await?;
        self.events.notify();
        Ok(())
    }

    /// Logs that the CLI began to make a picture with its own tool. Fails once
    /// the turn has to stop.
    pub(crate) async fn drawing(&self) -> Result<Drawing, Fault> {
        let mut tx = self.live().await?;
        let drawing = Drawing::begin(&mut tx, self.device, self.bot, self.session).await?;
        tx.commit().await?;
        self.events.notify();
        Ok(drawing)
    }

    /// Logs how the picture `drawing` ended; the picture itself, for which this
    /// session has no place, is not stored. Fails once the turn has to stop.
    pub(crate) async fn drawn(&self, drawing: &Drawing, made: &Drawn) -> Result<(), Fault> {
        let mut tx = self.live().await?;
        drawing.end(&mut tx, made, None).await?;
        tx.commit().await?;
        self.events.notify();
        Ok(())
    }

    /// A transaction in which the turn runs and its device is active.
    async fn live(&self) -> Result<Transaction<'static, Postgres>, Fault> {
        let mut tx = self.pool.begin().await?;
        lock_devices(&mut tx, &[self.device]).await?;
        crate::chat::turn_runs(&mut *tx, self.session, self.bot, self.turn).await?;
        Ok(tx)
    }

    /// Logs that the turn ends for its tool calls; answers the fault to
    /// [finish](Self::finish) it with.
    pub(crate) fn overrun(&self, limits: &Limits) -> Fault {
        limits.warn(self.session, self.turn);
        Fault::Runaway
    }

    /// Whether the turn waits for a paired device to decide an approval or
    /// answer a question.
    pub(crate) async fn waits_for_device(&self) -> Result<bool, Fault> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM croffle.approvals \
                 WHERE state = 'pending' AND session_id = $1 AND ai_turn = $2) \
             OR EXISTS (SELECT 1 FROM croffle.asking \
                 WHERE status = 'pending' AND session_id = $1 AND turn = $2)",
        )
        .bind(self.session)
        .bind(self.turn)
        .fetch_one(&self.pool)
        .await?)
    }

    /// End the turn and expire its approvals. Channel output is not copied
    /// into the app event stream; success stores only an empty ending marker.
    pub(crate) async fn finish(mut self, result: Result<(), Fault>) -> Result<(), Fault> {
        let mut tx = self.pool.begin().await?;
        let live: Option<(bool, bool)> = sqlx::query_as(
            "SELECT s.cancel_requested, EXISTS (SELECT 1 FROM croffle.devices d WHERE d.id = $3) \
             FROM croffle.sessions s \
             WHERE s.id = $1 AND (s.ai_turn = $2 OR $2 = ANY (s.parallel_turns)) FOR UPDATE OF s",
        )
        .bind(self.session)
        .bind(self.turn)
        .bind(self.device)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((cancelled, active)) = live else {
            return Err(Fault::Conflict);
        };
        leave(&mut tx, self.session, self.turn).await?;
        if cancelled {
            tools::asking::end(&mut tx, self.session, self.turn, tools::asking::CANCELLED).await?;
        }
        tools::expire(&mut tx, self.session, self.turn).await?;
        let outcome = if cancelled {
            events::append_in(
                &mut tx,
                self.device,
                event("ai_cancelled", self.bot, self.session, 0, ""),
            )
            .await?;
            Err(Fault::Conflict)
        } else if !active {
            let fault = Fault::Unauthorized;
            events::append_in(
                &mut tx,
                self.device,
                event("ai_failed", self.bot, self.session, 0, fault.code()),
            )
            .await?;
            Err(fault)
        } else if let Err(fault) = result {
            events::append_in(
                &mut tx,
                self.device,
                event("ai_failed", self.bot, self.session, 0, fault.code()),
            )
            .await?;
            Err(fault)
        } else {
            events::append_in(
                &mut tx,
                self.device,
                event("assistant", self.bot, self.session, 0, ""),
            )
            .await?;
            Ok(())
        };
        tx.commit().await?;
        self.events.notify();
        if let Some(lease) = self.lease.take() {
            lease.release().await;
        }
        outcome
    }
}

/// `Limited` once `connection` has started [`MAX_AUTOMATIC`] turns for bots
/// and webhooks within the hour. Its row stays locked until `tx` ends, so
/// that turns starting together count one after another; it comes before any
/// other lock, as in [`registry::pin`](crate::channels::registry::pin).
async fn admit(tx: &mut Transaction<'_, Postgres>, connection: &str) -> Result<(), Fault> {
    sqlx::query("SELECT 1 FROM croffle.channel_connections WHERE id = $1 FOR NO KEY UPDATE")
        .bind(connection)
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "DELETE FROM croffle.channel_automatic_turns \
         WHERE connection_id = $1 AND started_at <= clock_timestamp() - interval '1 hour'",
    )
    .bind(connection)
    .execute(&mut **tx)
    .await?;
    let started: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.channel_automatic_turns WHERE connection_id = $1",
    )
    .bind(connection)
    .fetch_one(&mut **tx)
    .await?;
    if started < MAX_AUTOMATIC {
        Ok(())
    } else {
        Err(Fault::Limited)
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let Some(lease) = self.lease.take() else {
            return;
        };
        let (pool, events, device, bot, session, turn) = (
            self.pool.clone(),
            self.events.clone(),
            self.device,
            self.bot,
            self.session,
            self.turn,
        );
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                let mut tx = match pool.begin().await {
                    Ok(tx) => tx,
                    Err(_) => {
                        lease.release().await;
                        return;
                    }
                };
                let locked: Option<(bool,)> = sqlx::query_as(
                    "SELECT cancel_requested FROM croffle.sessions \
                     WHERE id = $1 AND (ai_turn = $2 OR $2 = ANY (parallel_turns)) \
                     FOR UPDATE",
                )
                .bind(session)
                .bind(turn)
                .fetch_optional(&mut *tx)
                .await
                .ok()
                .flatten();
                if let Some((cancelled,)) = locked {
                    let done = async {
                        leave(&mut tx, session, turn).await?;
                        if cancelled {
                            tools::asking::end(&mut tx, session, turn, tools::asking::CANCELLED)
                                .await?;
                        }
                        tools::expire(&mut tx, session, turn).await?;
                        let ending = if cancelled {
                            event("ai_cancelled", bot, session, 0, "")
                        } else {
                            event("ai_failed", bot, session, 0, Fault::Unavailable.code())
                        };
                        events::append_in(&mut tx, device, ending).await?;
                        tx.commit().await?;
                        Ok::<(), Fault>(())
                    }
                    .await;
                    if done.is_ok() {
                        events.notify();
                    }
                }
                lease.release().await;
            });
        }
    }
}
