//! Shared bots, sessions, chat turns, and approvals of risky node actions.
//!
//! An engine has one bot roster and one conversation: every active device
//! sees and may act on every bot, session, and pending approval. Each
//! operation checks the device against the database first and again before
//! anything is dispatched on its behalf. The conversation itself lives only
//! in the event log; this module stores the roster, per-session reply
//! leases, and approvals.
//!
//! Nothing here executes action text. An allowed or approved action is
//! returned as an [`Action`] for the caller to route to a node, or to a
//! channel's linked room. A channel command is bound to the room linked
//! when it was requested; the binding is stored with its approval, so
//! neither a room change nor a restart redirects it.

use std::sync::Arc;
use std::time::Duration;

use croffle_proto::{MAX_CHAT_TEXT_BYTES, v1};
use serde::Serialize;
use sqlx::{PgPool, Postgres, Transaction};
use tokio::sync::mpsc;

use crate::Fault;
use crate::ai::Adapter;
use crate::auth::{Auth, Kind};
use crate::channels::Channels;
use crate::events::{self, Events};
use crate::risk;

const DEFAULT_BOT: &str = "croffle";
const MAX_NAME_CHARS: usize = 64;
const MAX_BOTS: i64 = 64;
const HAS_DEFAULT: &str = "SELECT EXISTS (SELECT 1 FROM croffle.bots WHERE is_default)";
/// Upper bound for one AI reply. The session lease outlives it, so a lease
/// can only expire after its turn has ended or its engine has died.
const REPLY_TIMEOUT: Duration = Duration::from_secs(300);
const LEASE: Duration = Duration::from_secs(330);

/// A bot and its session, as listed to every active device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Bot {
    pub id: i64,
    pub name: String,
    pub session_id: i64,
}

/// An action that may be dispatched: allowed by the risk classifier or
/// approved by an active device. `text` is the original action text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    pub session_id: i64,
    pub bot_id: i64,
    pub text: String,
    /// For a channel command, the room linked when it was requested; the
    /// command may only be sent there. `None` for node actions.
    pub room: Option<String>,
}

#[derive(Clone)]
pub struct Chat {
    pool: PgPool,
    events: Events,
    auth: Auth,
    adapter: Arc<dyn Adapter>,
}

impl Chat {
    pub fn new(pool: PgPool, events: Events, adapter: Arc<dyn Adapter>) -> Self {
        Self {
            auth: Auth::new(pool.clone()),
            pool,
            events,
            adapter,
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

    /// Every bot with its session, oldest first.
    pub async fn list(&self, device: i64) -> Result<Vec<Bot>, Fault> {
        self.active(device).await?;
        let rows: Vec<(i64, String, i64)> = sqlx::query_as(
            "SELECT b.id, b.name, s.id FROM croffle.bots b \
             JOIN croffle.sessions s ON s.bot_id = b.id ORDER BY b.id",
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
    /// Plain chat goes to the AI adapter, which streams pieces into `delta`;
    /// only the final, bounded reply is stored. An action the risk
    /// classifier allows is returned for dispatch; a risky one becomes a
    /// pending approval and returns `None`.
    ///
    /// A channel command is bound to the room `channels` links for its
    /// platform now. A malformed one is `Invalid` and an unlinked platform
    /// `Unavailable`; neither is stored nor sent to the AI.
    pub async fn send(
        &self,
        device: i64,
        session: i64,
        text: &str,
        channels: &Channels,
        delta: mpsc::Sender<String>,
    ) -> Result<Option<Action>, Fault> {
        if text.trim().is_empty() || text.len() > MAX_CHAT_TEXT_BYTES || text.contains('\0') {
            return Err(Fault::Invalid);
        }
        self.active(device).await?;
        let request = risk::parse(text)?;
        let room = match request.as_ref().and_then(risk::Request::platform) {
            Some(platform) => Some(channels.room(platform).ok_or(Fault::Unavailable)?),
            None => None,
        };
        let lease = Lease::acquire(&self.pool, session).await?;
        let turn = Turn {
            device,
            session,
            bot_id: lease.bot_id,
            text,
            request,
            room,
        };
        let result = self.turn(turn, delta).await;
        lease.release().await;
        result
    }

    async fn turn(
        &self,
        turn: Turn<'_>,
        delta: mpsc::Sender<String>,
    ) -> Result<Option<Action>, Fault> {
        let Turn {
            device,
            session,
            bot_id,
            text,
            request,
            room,
        } = turn;
        let risky = request
            .as_ref()
            .is_some_and(risk::Request::requires_approval);
        let mut tx = self.pool.begin().await?;
        let approval_id = if risky {
            sqlx::query_scalar(
                "INSERT INTO croffle.approvals (session_id, requested_by, action, room) \
                 VALUES ($1, $2, $3, $4) RETURNING id",
            )
            .bind(session)
            .bind(device)
            .bind(text)
            .bind(room)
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
        self.commit(tx).await?;
        if risky {
            return Ok(None);
        }

        // Everything below acts on the device's behalf.
        self.active(device).await?;
        if request.is_some() {
            return Ok(Some(Action {
                session_id: session,
                bot_id,
                text: text.to_owned(),
                room: room.map(str::to_owned),
            }));
        }
        let outcome = tokio::time::timeout(REPLY_TIMEOUT, self.adapter.complete(text, delta)).await;
        let reply = match outcome {
            Ok(Ok(mut reply)) => {
                reply.truncate(reply.floor_char_boundary(MAX_CHAT_TEXT_BYTES));
                event("assistant", bot_id, session, 0, &reply)
            }
            Ok(Err(fault)) => event("error", bot_id, session, 0, fault.code()),
            Err(_) => event("error", bot_id, session, 0, Fault::Unavailable.code()),
        };
        // A device revoked while the reply was generated gets nothing stored.
        self.active(device).await?;
        let mut tx = self.pool.begin().await?;
        events::append_in(&mut tx, device, reply).await?;
        self.commit(tx).await?;
        Ok(None)
    }

    /// Approves or denies a pending approval on behalf of any active device.
    /// The first decision wins; later ones get `Conflict`. Returns the
    /// action to dispatch when approved.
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
        let decided: Option<(i64, i64, String, Option<String>)> = sqlx::query_as(
            "UPDATE croffle.approvals a \
             SET state = $2, decided_by = $3, decided_at = now() \
             FROM croffle.sessions s \
             WHERE a.id = $1 AND a.state = 'pending' AND s.id = a.session_id \
             RETURNING a.session_id, s.bot_id, a.action, a.room",
        )
        .bind(approval_id)
        .bind(state)
        .bind(device)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((session_id, bot_id, text, room)) = decided else {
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
        Ok(approve.then_some(Action {
            session_id,
            bot_id,
            text,
            room,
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

/// One chat message being answered, with its parsed action and, for a
/// channel command, the room it is bound to.
struct Turn<'a> {
    device: i64,
    session: i64,
    bot_id: i64,
    text: &'a str,
    request: Option<risk::Request<'a>>,
    room: Option<&'a str>,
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
