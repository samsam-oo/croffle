//! Runs the managed connections ([`registry`]): one background task per
//! enabled connection, which keeps its provider session open and answers its
//! messages one at a time.
//!
//! The supervisor compares the running tasks with the stored connections
//! when a `settings_changed` event names them and every [`REFRESH`], which
//! also notices a revoked sponsor. Policy changes keep the provider session
//! and inbox worker; both read the latest configuration before new work.
//! Replacing credentials restarts only that connection's provider session,
//! with the old session ended before the replacement starts. Disabling,
//! deleting, or transferring a connection stops its running work.
//!
//! [`accept`] stores a message (`croffle.channel_inbox`, migration `0044`)
//! before the provider is told that it arrived, once however often it is
//! delivered. Text of a sender or room the connection does not allow is
//! never stored. Only what may still get an answer waits for the worker.
//! Everything else becomes background at once ([`kept::ambient`]),
//! also while an answer is being written, so talk in a busy room neither
//! waits nor takes the place of a question. Half of the places are kept for
//! messages of people that address the bot. An edit changes the message
//! wherever it is by then, and never asks for an answer.
//!
//! The worker takes a message out of its row before it processes it, so a
//! failure, a stop, or a crash can lose a reply but never repeat one. Each
//! answer counts against the limits of the connection and of its sender, if
//! it has any ([`within_rate`]), and nothing else does; a message over either
//! becomes background. A message still waiting after [`EXPIRY`], or when its
//! connection is disabled, given to another bot, or changed so that it no
//! longer allows the message, is dropped.
//!
//! Logs carry connection IDs and fault codes only. Run a single engine
//! instance with connections enabled, as for the linked rooms.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::{Arc, MutexGuard, PoisonError};
use std::time::Duration;

use crate::db::PgPool;
use croffle_proto::MAX_CHAT_TEXT_BYTES;
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::types::Json;
use sqlx::{Postgres, Transaction};
use tokio::sync::{Notify, OwnedMutexGuard};
use tokio::task::JoinHandle;
use tokio::time::{self, Instant, MissedTickBehavior};

use super::policy::{self, Incoming};
use super::registry::{self, Connection};
use super::{
    Inbox, Live, MAX_BACKOFF, MIN_BACKOFF, Managed, STABLE, conversation, discord, kept, slack,
};
use crate::http::AppState;
use crate::{Fault, guard};

/// Longest webhook payload, in bytes; a longer one is refused, never cut.
const MAX_HOOK_BYTES: usize = 64 * 1024;
/// Most messages of one connection waiting at once; those of [`Class::Spare`]
/// only while less than half of the places are taken.
const MAX_WAITING: i64 = 100;
/// The limit of one platform bot or webhook where the connection sets none
/// per user, so that two bots cannot keep each other going.
const BOT_RATE: Limit = Limit {
    most: 5,
    minutes: 1,
};
/// How long a message may wait for its turn, in seconds.
const EXPIRY: f64 = 30.0 * 60.0;
/// How long a chat message is recognized as delivered before, in days. A
/// webhook payload is for as long as its connection exists. Longer than any
/// limit counts back, which is a day at most.
const REMEMBERED: i32 = 30;
/// Longest time between looks at the stored connections, and at a
/// connection's waiting messages, when nothing wakes them.
const REFRESH: Duration = Duration::from_secs(30);

const CONNECTING: &str = "connecting";
const CONNECTED: &str = "connected";
const DISCONNECTED: &str = "disconnected";
const DISABLED: &str = "disabled";
const ERROR: &str = "error";

fn live(managed: &Managed) -> MutexGuard<'_, HashMap<String, Live>> {
    managed.live.lock().unwrap_or_else(PoisonError::into_inner)
}

fn set(state: &AppState, id: &str, status: &'static str) {
    let mut connections = live(&state.channels.managed);
    let changed = if let Some(live) = connections.get_mut(id) {
        let changed = live.status != status;
        live.status = status;
        changed
    } else {
        false
    };
    drop(connections);
    if changed {
        state
            .changes
            .publish(croffle_proto::v1::RpcMethod::ChannelsGet);
    }
}

/// Names the message a connection answers until this is dropped, also by
/// the abort that follows a change.
struct Answering<'a>(&'a Managed, &'a str);

impl<'a> Answering<'a> {
    fn start(state: &'a AppState, id: &'a str, m: Arc<Incoming>) -> Self {
        let managed = &state.channels.managed;
        if let Some(live) = live(managed).get_mut(id) {
            live.answering = Some(m);
        }
        Self(managed, id)
    }
}

impl Drop for Answering<'_> {
    fn drop(&mut self) {
        if let Some(live) = live(self.0).get_mut(self.1) {
            live.answering = None;
        }
    }
}

/// `connecting`, `connected`, `disconnected` (will retry), `error` (will
/// retry, but the provider or the stored secrets refused), or `disabled`,
/// also for a connection whose sponsor was revoked or that does not exist.
pub(crate) fn status(state: &AppState, id: &str) -> String {
    live(&state.channels.managed)
        .get(id)
        .map_or(DISABLED, |live| live.status)
        .to_owned()
}

/// Marks the provider session of `id` as established.
pub(crate) fn connected(state: &AppState, id: &str) {
    set(state, id, CONNECTED);
}

/// The open session of connection `c`.
struct Open<'a> {
    state: &'a AppState,
    c: &'a Connection,
}

#[async_trait::async_trait]
impl Inbox for Open<'_> {
    fn connected(&self) {
        connected(self.state, &self.c.id);
    }

    async fn connection(&self) -> Result<Connection, Fault> {
        let latest = registry::get(&self.state.pool, &self.c.id).await?;
        registry::current(&self.state.pool, &latest).await?;
        if latest.generation != self.c.generation
            || latest.sponsor != self.c.sponsor
            || latest.config.owner != self.c.config.owner
        {
            return Err(Fault::Conflict);
        }
        Ok(latest)
    }

    async fn accept(&self, c: &Connection, message: Incoming) -> Result<(), Fault> {
        accept(self.state, c, message).await
    }
}

/// Runs until the workspace stops. Call once.
pub(super) async fn supervise(state: AppState) {
    let mut wake = state.events.subscribe();
    let mut tick = time::interval(REFRESH);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut running = HashMap::new();
    let mut seen = state.events.latest().await.unwrap_or_default();
    loop {
        let due = tokio::select! {
            _ = tick.tick() => Ok(true),
            _ = wake.recv() => {
                // One look covers every wake-up so far.
                wake = wake.resubscribe();
                changed(&state.pool, &mut seen).await
            }
        };
        let done = match due {
            // Each runs whether or not the other fails.
            Ok(true) => {
                let refreshed = refresh(&state, &mut running).await;
                refreshed.and(sweep(&state.pool).await)
            }
            Ok(false) => Ok(()),
            Err(fault) => Err(fault),
        };
        if let Err(fault) = done {
            tracing::warn!(fault = %fault, "channel connections not refreshed");
        }
    }
}

/// Whether the connections changed after event `seen`, which moves to the
/// newest event.
async fn changed(pool: &PgPool, seen: &mut i64) -> Result<bool, Fault> {
    let (newest, changed): (Option<i64>, Option<bool>) = sqlx::query_as(
        "SELECT max(cursor), bool_or(kind = 'settings_changed' AND text = 'channel_connections') \
         FROM croffle.events WHERE cursor > $1",
    )
    .bind(*seen)
    .fetch_one(pool)
    .await?;
    *seen = newest.unwrap_or(*seen);
    Ok(changed.unwrap_or(false))
}

struct Running {
    id: String,
    managed: Arc<Managed>,
    connection: Connection,
    task: JoinHandle<()>,
    listener: Option<JoinHandle<()>>,
    wake: Arc<Notify>,
    changes: crate::changes::Changes,
}

// Dropping a JoinHandle alone detaches the provider session. Suspension
// must stop it even when the supervisor is between refreshes.
impl Drop for Running {
    fn drop(&mut self) {
        self.task.abort();
        if let Some(listener) = &self.listener {
            listener.abort();
        }
        self.managed.sessions.forget(&self.id);
        if live(&self.managed).remove(&self.id).is_some() {
            self.changes
                .publish(croffle_proto::v1::RpcMethod::ChannelsGet);
        }
    }
}

/// Makes `running` match the stored connections. While the database does
/// not answer, everything keeps running: each write checks again.
async fn refresh(state: &AppState, running: &mut HashMap<String, Running>) -> Result<(), Fault> {
    let mut wanted = HashMap::new();
    let mut stopped = Vec::new();
    for c in registry::list(&state.pool).await? {
        let usable = if c.config.enabled {
            registry::current(&state.pool, &c).await
        } else {
            Err(Fault::Forbidden)
        };
        match usable {
            Ok(()) => {
                wanted.insert(c.id.clone(), c);
            }
            Err(Fault::Unavailable) => return Err(Fault::Unavailable),
            // Changed since the list was read; the event of that change
            // brings the next refresh, and its messages still count.
            Err(Fault::Conflict) => {}
            Err(_) => stopped.push(c.id),
        }
    }
    let ended: Vec<_> = running
        .extract_if(|id, run| {
            run.task.is_finished()
                || wanted.get(id).is_none_or(|c| {
                    c.sponsor != run.connection.sponsor
                        || c.config.owner != run.connection.config.owner
                })
        })
        .collect();
    for (id, mut run) in ended {
        run.task.abort();
        if let Some(listener) = run.listener.take() {
            listener.abort();
            let _ = listener.await;
        }
        if (&mut run.task).await.is_err_and(|error| error.is_panic()) {
            // The payload may quote message text.
            tracing::error!(connection = id, "channel connection panicked");
        }
    }
    for (id, c) in wanted {
        match running.entry(id) {
            Entry::Occupied(mut entry) => {
                let running = entry.get_mut();
                if c.generation != running.connection.generation
                    || running
                        .listener
                        .as_ref()
                        .is_some_and(JoinHandle::is_finished)
                {
                    if let Some(listener) = running.listener.take() {
                        listener.abort();
                        let _ = listener.await;
                    }
                    set(state, &c.id, CONNECTING);
                    running.listener = listener(state, &c);
                }
                if c.revision != running.connection.revision {
                    running.wake.notify_one();
                }
                running.connection = c;
            }
            Entry::Vacant(entry) => {
                let wake = open(state, &c);
                entry.insert(Running {
                    id: c.id.clone(),
                    managed: Arc::clone(&state.channels.managed),
                    connection: c.clone(),
                    listener: listener(state, &c),
                    task: tokio::spawn(run(state.clone(), c, Arc::clone(&wake))),
                    wake,
                    changes: state.changes.clone(),
                });
            }
        }
    }
    for id in &stopped {
        state.channels.managed.sessions.forget(id);
    }
    sqlx::query(
        "UPDATE croffle.channel_inbox SET message = NULL \
         WHERE message IS NOT NULL AND connection_id = ANY ($1)",
    )
    .bind(&stopped)
    .execute(&state.pool)
    .await?;
    Ok(())
}

/// Lists `c` as running; answers the signal that wakes its worker.
fn open(state: &AppState, c: &Connection) -> Arc<Notify> {
    let mut connections = live(&state.channels.managed);
    let live = connections.entry(c.id.clone()).or_insert_with(|| Live {
        status: CONNECTING,
        wake: Arc::default(),
        answering: None,
        moving: Arc::default(),
    });
    // A webhook has no session that could be down.
    live.status = match c.config.provider.as_str() {
        "discord" | "slack" => CONNECTING,
        _ => CONNECTED,
    };
    let wake = Arc::clone(&live.wake);
    drop(connections);
    state
        .changes
        .publish(croffle_proto::v1::RpcMethod::ChannelsGet);
    wake
}

/// Drops messages that waited too long and conversation text past its
/// retention, and forgets chat messages no provider delivers again.
async fn sweep(pool: &PgPool) -> Result<(), Fault> {
    sqlx::query(
        "UPDATE croffle.channel_inbox SET message = NULL \
         WHERE message IS NOT NULL AND accepted_at <= now() - make_interval(secs => $1)",
    )
    .bind(EXPIRY)
    .execute(pool)
    .await?;
    sqlx::query(
        "DELETE FROM croffle.channel_inbox \
         WHERE digest IS NULL AND accepted_at <= now() - make_interval(days => $1)",
    )
    .bind(REMEMBERED)
    .execute(pool)
    .await?;
    kept::expire(pool).await
}

/// The inbox worker is independent of the provider session: rotating a
/// token cannot cancel a claimed message or create a second worker.
async fn run(state: AppState, c: Connection, wake: Arc<Notify>) {
    match c.config.provider.as_str() {
        "discord" | "slack" | "incoming" => work(&state, &c, &wake).await,
        // An outgoing webhook only sends, on request.
        _ => std::future::pending().await,
    }
}

fn listener(state: &AppState, c: &Connection) -> Option<JoinHandle<()>> {
    if !matches!(c.config.provider.as_str(), "discord" | "slack") {
        return None;
    }
    let state = state.clone();
    let c = c.clone();
    Some(tokio::spawn(async move { listen(&state, &c).await }))
}

/// Keeps the provider session of `c` open.
async fn listen(state: &AppState, c: &Connection) {
    let mut delay = MIN_BACKOFF;
    loop {
        set(state, &c.id, CONNECTING);
        let started = Instant::now();
        let ended = session(state, c).await;
        set(state, &c.id, after(ended));
        match ended {
            Ok(()) => tracing::info!(connection = c.id, "channel session ended"),
            Err(fault) => {
                tracing::warn!(connection = c.id, fault = %fault, "channel session failed");
            }
        }
        if started.elapsed() >= STABLE {
            delay = MIN_BACKOFF;
        }
        time::sleep(delay).await;
        delay = (delay * 2).min(MAX_BACKOFF);
    }
}

/// The status between a session that ended like this and the next one.
fn after(ended: Result<(), Fault>) -> &'static str {
    match ended {
        Ok(()) | Err(Fault::Unavailable | Fault::Limited) => DISCONNECTED,
        Err(_) => ERROR,
    }
}

async fn session(state: &AppState, c: &Connection) -> Result<(), Fault> {
    let inbox = Open { state, c };
    let latest = inbox.connection().await?;
    let secrets = registry::secrets(&state.pool, &latest)?;
    if latest.config.provider == "discord" {
        discord::listen(&state.channels, &inbox, &latest, &secrets).await
    } else {
        slack::listen(&state.channels, &inbox, &latest, &secrets).await
    }
}

/// How a message may wait for the worker.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    /// Not at all, since nothing answers it.
    Background,
    /// Only in places to spare: what does not address the bot itself, may
    /// need an answer only after the one before it, or is from a bot.
    Spare,
    /// In any place: a person addresses the bot, or a webhook delivers.
    Addressed,
}

/// Stores `m` for the worker of `c`, or as background when nothing would
/// answer it or too much waits already. After `Ok` the provider may be told
/// that it arrived; that is also the answer for a message stored before and
/// for a chat message that is ignored: refused by [`policy::refusal`] or
/// without a usable ID. After an error nothing is stored. An edit only
/// changes what is stored ([`revise`]).
///
/// Where the answers to one sender are limited ([`each`]), at most twice as
/// many of their messages wait as the limit allows, whatever time it counts
/// over, and one of [`Class::Spare`] only while fewer than the limit do.
///
/// A webhook payload counts as the same when its text is, whatever its ID.
/// For webhooks a sender that is not one is `Forbidden`, a bad ID or a text
/// over [`MAX_HOOK_BYTES`] `Invalid`, and one past [`MAX_WAITING`] or the
/// connection's rate `Limited`. A connection that changed or stopped fails
/// as [`registry::pin`] does. Credential-shaped text is stored as
/// [`guard::WITHHELD`], and chat text is cut to [`MAX_CHAT_TEXT_BYTES`].
pub(crate) async fn accept(state: &AppState, c: &Connection, mut m: Incoming) -> Result<(), Fault> {
    let hook = c.config.provider == "incoming";
    match policy::refusal(c, &m) {
        None => {}
        Some("invalid") if hook => return Err(Fault::Invalid),
        Some(_) if hook => return Err(Fault::Forbidden),
        Some(_) => return Ok(()),
    }
    let named = [&m.id, &m.room, &m.sender]
        .into_iter()
        .chain(&m.thread)
        .all(|id| super::valid_id(id));
    if hook && (!named || m.text.len() > MAX_HOOK_BYTES) {
        return Err(Fault::Invalid);
    }
    if !named {
        // Skipped rather than failed, so it cannot stall the session.
        tracing::warn!(connection = c.id, "channel message without a usable id");
        return Ok(());
    }
    // Of the text as sent: withheld texts are all alike.
    let digest = hook.then(|| Sha256::digest(m.text.as_bytes()).to_vec());
    if m.text.contains('\0') {
        m.text = m.text.replace('\0', "\u{FFFD}");
    }
    m.text = guard::withhold(m.text);
    if !hook && m.text.len() > MAX_CHAT_TEXT_BYTES {
        m.text = super::fit(&m.text, MAX_CHAT_TEXT_BYTES).to_owned();
    }
    if m.edited {
        return revise(state, c, &m).await;
    }
    let class = if hook {
        Class::Addressed
    } else {
        classify(state, c, &m).await?
    };

    let mut tx = lock(&state.pool, c).await?;
    let (known, waiting, own): (bool, i64, i64) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM croffle.channel_inbox \
                        WHERE connection_id = $1 AND room = $2 AND message_id = $3) \
             OR EXISTS (SELECT 1 FROM croffle.channel_inbox \
                        WHERE connection_id = $1 AND digest = $4), \
             count(*), count(*) FILTER (WHERE sender = $5) \
         FROM croffle.channel_inbox WHERE connection_id = $1 AND message IS NOT NULL",
    )
    .bind(&c.id)
    .bind(&m.room)
    .bind(&m.id)
    .bind(digest.as_deref())
    .bind(&m.sender)
    .fetch_one(&mut *tx)
    .await?;
    if known {
        return Ok(());
    }
    let each = i64::from(each(c, &m).most);
    let place = match class {
        Class::Background => false,
        Class::Spare => waiting < MAX_WAITING / 2 && (each == 0 || own < each),
        Class::Addressed => waiting < MAX_WAITING && (each == 0 || own < 2 * each),
    };
    let admitted = place && (!hook || within_rate(&mut *tx, c, &m).await?);
    if !admitted && class != Class::Background {
        tracing::warn!(connection = c.id, "channel message over the limit");
        if hook {
            return Err(Fault::Limited);
        }
    }
    sqlx::query(
        "INSERT INTO croffle.channel_inbox \
             (connection_id, room, message_id, sender, digest, message, counted_at) \
         VALUES ($1, $2, $3, $4, $5, $6, CASE WHEN $7 THEN now() END)",
    )
    .bind(&c.id)
    .bind(&m.room)
    .bind(&m.id)
    .bind(&m.sender)
    .bind(digest.as_deref())
    .bind(admitted.then_some(Json(&m)))
    .bind(hook)
    .execute(&mut *tx)
    .await?;
    if !admitted {
        kept::ambient(&mut tx, c, &m).await?;
    }
    tx.commit().await?;
    if admitted && let Some(live) = live(&state.channels.managed).get(&c.id) {
        live.wake.notify_one();
    }
    Ok(())
}

/// A transaction of [`registry::pin`] that is the only one to accept
/// something for `c`.
async fn lock(pool: &PgPool, c: &Connection) -> Result<Transaction<'static, Postgres>, Fault> {
    let mut tx = registry::pin(pool, c).await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('channel_inbox ' || $1, 0))")
        .bind(&c.id)
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}

/// Waits for [`Live::moving`] of `c`. Take it before any transaction.
async fn moving(state: &AppState, c: &Connection) -> OwnedMutexGuard<()> {
    let lock = live(&state.channels.managed)
        .get(&c.id)
        .map(|live| Arc::clone(&live.moving))
        .unwrap_or_default();
    lock.lock_owned().await
}

/// How the chat message `m` may wait.
async fn classify(state: &AppState, c: &Connection, m: &Incoming) -> Result<Class, Fault> {
    let person = !m.automated();
    // Before the decision, which sees what an answer that ends in between
    // has changed.
    let awaited = person && !m.dm && awaited(state, c, m).await?;
    let decision = policy::decide(&state.pool, c, m, true).await?;
    Ok(match (decision.action.as_str(), decision.reason.as_str()) {
        ("respond", "dm" | "mention" | "reply") if person => Class::Addressed,
        ("respond", _) | (_, "receive_only") => Class::Spare,
        (_, "other_bot") if awaited => Class::Spare,
        (_, "unmatched") if awaited && policy::may_follow(c, m) => Class::Spare,
        _ => Class::Background,
    })
}

/// Whether `c` still has to answer a message after which it may hold the
/// conversation `m` is part of, so that `m` may follow.
async fn awaited(state: &AppState, c: &Connection, m: &Incoming) -> Result<bool, Fault> {
    let pool = &state.pool;
    let rules = c.config.rules_for(&m.room);
    let leads = |before: &Incoming| {
        before.room == m.room
            && (!rules.initiator_only || before.sender == m.sender)
            && match &m.thread {
                None => before.thread.is_none() || rules.reply == "channel",
                // The answer may open the thread on the message itself.
                Some(thread) => before.thread.as_ref() == Some(thread) || before.id == *thread,
            }
    };
    let waiting: Vec<Json<Value>> = sqlx::query_scalar(
        "SELECT message - 'text' FROM croffle.channel_inbox \
         WHERE connection_id = $1 AND room = $2 AND message IS NOT NULL",
    )
    .bind(&c.id)
    .bind(&m.room)
    .fetch_all(pool)
    .await?;
    // A message is being answered before it stops waiting, so in this order
    // it is not missed.
    Ok(waiting
        .iter()
        .any(|Json(before)| Incoming::deserialize(before).is_ok_and(|before| leads(&before)))
        || live(&state.channels.managed)
            .get(&c.id)
            .and_then(|live| live.answering.as_deref())
            .is_some_and(leads))
}

/// Applies the edit `m` to the message of the same sender accepted before,
/// waiting or not; any other edit is ignored. A message that would need an
/// answer only because of the edit gets none and becomes background.
async fn revise(state: &AppState, c: &Connection, m: &Incoming) -> Result<(), Fault> {
    let pool = &state.pool;
    let _moving = moving(state, c).await;
    let known: Option<(i64, Option<Json<Value>>)> = sqlx::query_as(
        "SELECT position, message FROM croffle.channel_inbox \
         WHERE connection_id = $1 AND room = $2 AND message_id = $3 AND sender = $4",
    )
    .bind(&c.id)
    .bind(&m.room)
    .bind(&m.id)
    .bind(&m.sender)
    .fetch_optional(pool)
    .await?;
    let Some((position, waiting)) = known else {
        return Ok(());
    };
    let revised = if let Some(Json(waiting)) = waiting {
        let Ok(original) = serde_json::from_value::<Incoming>(waiting) else {
            return Ok(());
        };
        if (
            &original.thread,
            original.dm,
            original.bot,
            original.webhook,
        ) != (&m.thread, m.dm, m.bot, m.webhook)
        {
            return Ok(());
        }
        let before = triggered(pool, c, &original).await?;
        let revised = Incoming {
            text: m.text.clone(),
            ..original
        };
        let keep = before || !triggered(pool, c, &revised).await?;
        Some((revised, keep))
    } else {
        None
    };

    let mut tx = lock(pool, c).await?;
    if let Some((revised, keep)) = &revised {
        // Not one that waited too long and was dropped since.
        let waits = sqlx::query(
            "UPDATE croffle.channel_inbox SET message = $2 \
             WHERE position = $1 AND message IS NOT NULL",
        )
        .bind(position)
        .bind(keep.then_some(Json(revised)))
        .execute(&mut *tx)
        .await?
        .rows_affected()
            == 1;
        if waits && !keep {
            kept::ambient(&mut tx, c, revised).await?;
        }
    } else {
        kept::ambient(&mut tx, c, m).await?;
    }
    Ok(tx.commit().await?)
}

/// Whether `m` has a trigger of its own, and does not only follow.
async fn triggered(pool: &PgPool, c: &Connection, m: &Incoming) -> Result<bool, Fault> {
    let decision = policy::decide(pool, c, m, true).await?;
    Ok(decision.reason == "receive_only"
        || decision.action == "respond" && decision.reason != "follow")
}

/// At most `most` answers in any `minutes` minutes; no limit when `most` is
/// 0.
struct Limit {
    most: u32,
    minutes: u32,
}

/// The limit for the sender of `m`.
fn each(c: &Connection, m: &Incoming) -> Limit {
    match c.config.user_rate {
        0 if m.automated() => BOT_RATE,
        most => Limit {
            most,
            minutes: c.config.user_rate_minutes,
        },
    }
}

/// Whether the limit of `c` and that for the sender of `m` allow another
/// answer now, each over its own time. Bots are answered only while less
/// than half of the connection's limit is used, so people always have the
/// rest.
async fn within_rate(
    db: impl sqlx::PgExecutor<'_>,
    c: &Connection,
    m: &Incoming,
) -> Result<bool, Fault> {
    let all = Limit {
        most: if m.automated() {
            c.config.rate.div_ceil(2)
        } else {
            c.config.rate
        },
        minutes: c.config.rate_minutes,
    };
    let each = each(c, m);
    // Only as far back as a limit counts.
    let Some(longest) = [&all, &each]
        .into_iter()
        .filter(|limit| limit.most > 0)
        .map(|limit| limit.minutes)
        .max()
    else {
        return Ok(true);
    };
    Ok(sqlx::query_scalar(
        "SELECT ($2 = 0 OR count(*) FILTER ( \
                 WHERE counted_at > now() - $3 * interval '1 minute') < $2) \
             AND ($5 = 0 OR count(*) FILTER ( \
                 WHERE sender = $4 AND counted_at > now() - $6 * interval '1 minute') < $5) \
         FROM croffle.channel_inbox \
         WHERE connection_id = $1 AND counted_at > now() - $7 * interval '1 minute'",
    )
    .bind(&c.id)
    .bind(i64::from(all.most))
    .bind(f64::from(all.minutes))
    .bind(&m.sender)
    .bind(i64::from(each.most))
    .bind(f64::from(each.minutes))
    .bind(f64::from(longest))
    .fetch_one(db)
    .await?)
}

/// Processes the waiting messages of `c`, oldest first, one at a time.
async fn work(state: &AppState, c: &Connection, wake: &Notify) {
    let mut revision = None;
    loop {
        let next = async {
            let latest = registry::get(&state.pool, &c.id).await?;
            registry::current(&state.pool, &latest).await?;
            if revision != Some(latest.revision) {
                prune(&state.pool, &latest).await?;
                revision = Some(latest.revision);
            }
            next(state, &latest).await
        };
        match next.await {
            Ok(true) => continue,
            Ok(false) => {}
            Err(fault) => {
                tracing::warn!(connection = c.id, fault = %fault, "channel inbox not read");
            }
        }
        // A message stored since the look above left a permit, so the wait
        // ends at once; the timeout covers a failed look and expired waits.
        let _ = time::timeout(REFRESH, wake.notified()).await;
    }
}

/// Drops the waiting messages that `c`, as it is now, no longer allows.
async fn prune(pool: &PgPool, c: &Connection) -> Result<(), Fault> {
    let mut tx = registry::pin(pool, c).await?;
    let waiting: Vec<(i64, Json<Value>)> = sqlx::query_as(
        "SELECT position, message - 'text' FROM croffle.channel_inbox \
         WHERE connection_id = $1 AND message IS NOT NULL",
    )
    .bind(&c.id)
    .fetch_all(&mut *tx)
    .await?;
    let refused: Vec<i64> = waiting
        .into_iter()
        .filter(|(_, Json(message))| {
            Incoming::deserialize(message).map_or(true, |m| policy::refusal(c, &m).is_some())
        })
        .map(|(position, _)| position)
        .collect();
    if !refused.is_empty() {
        sqlx::query("UPDATE croffle.channel_inbox SET message = NULL WHERE position = ANY ($1)")
            .bind(&refused)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Takes the oldest waiting message of `c` and processes it to its end; one
/// that gets no answer becomes background as it is taken. `false` when none
/// may be taken now.
async fn next(state: &AppState, c: &Connection) -> Result<bool, Fault> {
    // A draining engine leaves its messages to the one that replaces it.
    let Ok(_pass) = state.drain().automatic() else {
        return Ok(false);
    };
    registry::current(&state.pool, c).await?;
    let moving = moving(state, c).await;
    let waiting: Option<(i64, Json<Value>)> = sqlx::query_as(
        "SELECT position, message FROM croffle.channel_inbox \
         WHERE connection_id = $1 AND message IS NOT NULL \
           AND accepted_at > now() - make_interval(secs => $2) \
         ORDER BY position LIMIT 1",
    )
    .bind(&c.id)
    .bind(EXPIRY)
    .fetch_optional(&state.pool)
    .await?;
    let Some((position, Json(message))) = waiting else {
        return Ok(false);
    };
    // The connection may have changed since the message was accepted.
    let message = serde_json::from_value::<Incoming>(message)
        .ok()
        .filter(|m| policy::refusal(c, m).is_none())
        .map(Arc::new);
    let (mut counted, mut process) = (false, true);
    // Only what would be answered counts, so talk in a busy room does not
    // use up the rate. A webhook was counted when it was accepted.
    if c.config.provider != "incoming"
        && let Some(m) = &message
    {
        let decision = policy::decide(&state.pool, c, m, true).await?;
        counted = decision.action == "respond";
        if counted && !within_rate(&state.pool, c, m).await? {
            tracing::warn!(connection = c.id, "channel message over the limit");
            counted = false;
        }
        process = counted || decision.reason == "receive_only";
    }
    // Before the claim, as [`awaited`] looks here after the inbox.
    let _answering = message
        .as_ref()
        .filter(|_| counted)
        .map(|m| Answering::start(state, &c.id, Arc::clone(m)));
    // A message accepted since a change is for the worker that follows.
    let mut tx = registry::pin(&state.pool, c).await?;
    let claimed = sqlx::query(
        "UPDATE croffle.channel_inbox \
         SET message = NULL, counted_at = CASE WHEN $2 THEN now() ELSE counted_at END \
         WHERE position = $1 AND message IS NOT NULL",
    )
    .bind(position)
    .bind(counted)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        == 1;
    if claimed
        && !process
        && let Some(m) = &message
    {
        kept::ambient(&mut tx, c, m).await?;
    }
    tx.commit().await?;
    if claimed
        && process
        && let Some(m) = &message
        && let Err(fault) = conversation::process(state, c, m, moving).await
    {
        tracing::warn!(connection = c.id, fault = %fault, "channel message not processed");
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    mod reload;

    use serde_json::json;

    use super::*;
    use crate::testing::Database;

    const ROOM: &str = "C0ROOM";
    const USER: &str = "U0USER";
    const SELF: &str = "U0SELF";

    fn connection(id: char, mut config: Value) -> Connection {
        config["name"] = "Test".into();
        config["owner"] = 1.into();
        config["enabled"] = true.into();
        let webhook = matches!(config["provider"].as_str(), Some("incoming" | "outgoing"));
        Connection {
            id: id.to_string().repeat(32),
            revision: 1,
            sponsor: 1,
            identity: if webhook { "" } else { SELF }.to_owned(),
            generation: id.to_string().repeat(64),
            config: serde_json::from_value(config).expect("config"),
        }
    }

    fn slack(id: char) -> Connection {
        let rules = json!({ "receive_only": false });
        connection(
            id,
            json!({ "provider": "slack", "rooms": [ROOM], "users": [USER], "rules": rules }),
        )
    }

    /// One that mentions the bot.
    fn message(id: &str, text: &str) -> Incoming {
        Incoming {
            id: id.to_owned(),
            room: ROOM.to_owned(),
            sender: USER.to_owned(),
            text: text.to_owned(),
            mentioned: true,
            ..Incoming::default()
        }
    }

    /// One that needs no answer by itself.
    fn chatter(id: &str, thread: Option<&str>) -> Incoming {
        Incoming {
            thread: thread.map(str::to_owned),
            mentioned: false,
            ..message(id, "by the way")
        }
    }

    fn delivery(id: &str, text: &str) -> Incoming {
        Incoming {
            room: "hook".to_owned(),
            sender: "webhook".to_owned(),
            mentioned: false,
            ..message(id, text)
        }
    }

    /// Stores `c` past the registry, which would ask the provider about it.
    async fn store(db: &Database, c: &mut Connection) {
        c.sponsor = db.pair().await;
        sqlx::query(
            "INSERT INTO croffle.channel_connections \
                 (id, revision, sponsor, identity, generation, config) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(&c.id)
        .bind(c.revision)
        .bind(c.sponsor)
        .bind(&c.identity)
        .bind(&c.generation)
        .bind(Json(&c.config))
        .execute(&db.pool)
        .await
        .expect("store the connection");
    }

    async fn update(db: &Database, c: &mut Connection) {
        c.revision += 1;
        sqlx::query(
            "UPDATE croffle.channel_connections SET revision = $2, config = $3 WHERE id = $1",
        )
        .bind(&c.id)
        .bind(c.revision)
        .bind(Json(&c.config))
        .execute(&db.pool)
        .await
        .expect("update the connection");
    }

    /// The ID and waiting text of every row, in order.
    async fn rows(db: &Database) -> Vec<(String, Option<String>)> {
        sqlx::query_as(
            "SELECT message_id, message ->> 'text' FROM croffle.channel_inbox ORDER BY position",
        )
        .fetch_all(&db.pool)
        .await
        .expect("inbox")
    }

    fn row(id: &str, text: Option<&str>) -> (String, Option<String>) {
        (id.to_owned(), text.map(str::to_owned))
    }

    /// The IDs of the waiting messages, in order.
    async fn waiting(db: &Database) -> Vec<String> {
        rows(db)
            .await
            .into_iter()
            .filter_map(|(id, text)| text.map(|_| id))
            .collect()
    }

    /// The ID and text of everything kept as background.
    async fn background(db: &Database) -> Vec<(String, String)> {
        sqlx::query_as(
            "SELECT message_id, text FROM croffle.channel_history \
             WHERE conversation_id IS NULL ORDER BY id",
        )
        .fetch_all(&db.pool)
        .await
        .expect("history")
    }

    /// Lets `count` messages of others wait for `c`.
    async fn fill(db: &Database, c: &Connection, count: i64) {
        sqlx::query(
            "INSERT INTO croffle.channel_inbox (connection_id, room, message_id, sender, message) \
             SELECT $1, 'C0BUSY', 'fill' || n, 'U0BUSY', \
                 jsonb_build_object('id', 'fill' || n, 'room', 'C0BUSY', 'sender', 'U0BUSY') \
             FROM generate_series(1, $2) n",
        )
        .bind(&c.id)
        .bind(count)
        .execute(&db.pool)
        .await
        .expect("fill the inbox");
    }

    /// Counts `count` answers to `sender` that `c` gave `minutes` ago.
    async fn spent(db: &Database, c: &Connection, sender: &str, count: i32, minutes: i32) {
        sqlx::query(
            "INSERT INTO croffle.channel_inbox \
                 (connection_id, room, message_id, sender, accepted_at, counted_at) \
             SELECT $1, $2, gen_random_uuid()::text, $3, answered.time, answered.time \
             FROM generate_series(1, $4), \
                 (SELECT now() - make_interval(mins => $5) AS time) answered",
        )
        .bind(&c.id)
        .bind(ROOM)
        .bind(sender)
        .bind(count)
        .bind(minutes)
        .execute(&db.pool)
        .await
        .expect("count answers");
    }

    /// Counts an answer to the message `id` now.
    async fn answered(db: &Database, id: &str) {
        sqlx::query(
            "UPDATE croffle.channel_inbox SET message = NULL, counted_at = now() \
             WHERE message_id = $1",
        )
        .bind(id)
        .execute(&db.pool)
        .await
        .expect("answer");
    }

    #[test]
    fn only_refusals_are_errors() {
        assert_eq!(after(Ok(())), DISCONNECTED);
        assert_eq!(after(Err(Fault::Unavailable)), DISCONNECTED);
        assert_eq!(after(Err(Fault::Unauthorized)), ERROR);
    }

    #[tokio::test]
    async fn a_message_is_stored_once_and_without_refused_text() {
        let db = Database::create().await;
        let state = AppState::new(db.pool.clone());
        let mut c = slack('1');
        store(&db, &mut c).await;

        let secret = format!("Authorization: Bearer {}", "Ab1".repeat(8));
        let stranger = Incoming {
            sender: "U0OTHER".to_owned(),
            ..message("4", "private")
        };
        for m in [
            message("1", "first"),
            message("1", "again"),
            message("2", "nul \0"),
            message("3", &secret),
            stranger,
            message("not an id", "skipped"),
        ] {
            assert_eq!(accept(&state, &c, m).await, Ok(()));
        }
        assert_eq!(
            rows(&db).await,
            [
                row("1", Some("first")),
                row("2", Some("nul \u{FFFD}")),
                row("3", Some(guard::WITHHELD)),
            ]
        );

        // A session holding an earlier policy must not acknowledge anything.
        let stale = c.clone();
        c.config.rate = 1;
        update(&db, &mut c).await;
        assert!(accept(&state, &stale, message("5", "late")).await.is_err());
        assert_eq!(rows(&db).await.len(), 3);
        db.drop().await;
    }

    /// A message that arrives while the connection is being changed must not
    /// wait for the next owner.
    #[tokio::test]
    async fn a_message_during_a_change_is_not_stored() {
        let db = Database::create().await;
        let state = AppState::new(db.pool.clone());
        let mut c = slack('9');
        store(&db, &mut c).await;
        let mut change = db.pool.begin().await.expect("begin");
        sqlx::query(
            "UPDATE croffle.channel_connections \
             SET revision = revision + 1, config = jsonb_set(config, '{rate}', '1')",
        )
        .execute(&mut *change)
        .await
        .expect("change the connection");
        let mut late = Box::pin(accept(&state, &c, message("1", "hello")));
        let waited = time::timeout(Duration::from_millis(300), &mut late).await;
        assert!(waited.is_err(), "it did not wait for the change");
        change.commit().await.expect("commit");
        assert_eq!(late.await, Err(Fault::Conflict));
        assert!(rows(&db).await.is_empty());
        db.drop().await;
    }

    #[tokio::test]
    async fn a_replayed_payload_and_one_over_the_rate_are_refused() {
        let db = Database::create().await;
        let state = AppState::new(db.pool.clone());
        let mut c = connection('2', json!({ "provider": "incoming", "rate": 2 }));
        store(&db, &mut c).await;

        assert_eq!(
            accept(&state, &c, delivery("a", r#"{"n":1}"#)).await,
            Ok(())
        );
        // Neither the ID nor the payload runs twice, also once processed.
        sqlx::query("UPDATE croffle.channel_inbox SET message = NULL")
            .execute(&db.pool)
            .await
            .expect("claim");
        for replay in [delivery("a", r#"{"n":2}"#), delivery("b", r#"{"n":1}"#)] {
            assert_eq!(accept(&state, &c, replay).await, Ok(()));
        }
        assert_eq!(rows(&db).await, [row("a", None)]);

        assert_eq!(
            accept(&state, &c, delivery("c", r#"{"n":3}"#)).await,
            Ok(())
        );
        let over = delivery("d", r#"{"n":4}"#);
        assert_eq!(accept(&state, &c, over.clone()).await, Err(Fault::Limited));
        sqlx::query("UPDATE croffle.channel_inbox SET counted_at = now() - interval '2 minutes'")
            .execute(&db.pool)
            .await
            .expect("a minute later");
        assert_eq!(
            accept(&state, &c, over).await,
            Ok(()),
            "a refused one may come again"
        );

        let long = delivery("e", &"x".repeat(MAX_HOOK_BYTES + 1));
        assert_eq!(accept(&state, &c, long).await, Err(Fault::Invalid));
        let posing = message("f", "{}");
        assert_eq!(accept(&state, &c, posing).await, Err(Fault::Forbidden));

        // Payloads stay known for good, chat messages do not.
        sqlx::query("UPDATE croffle.channel_inbox SET accepted_at = now() - interval '1 year'")
            .execute(&db.pool)
            .await
            .expect("a year later");
        sweep(&db.pool).await.expect("sweep");
        assert_eq!(
            rows(&db).await,
            [row("a", None), row("c", None), row("d", None)]
        );
        db.drop().await;
    }

    #[tokio::test]
    async fn waiting_messages_are_dropped_when_late_or_no_longer_allowed() {
        let db = Database::create().await;
        let state = AppState::new(db.pool.clone());
        let mut c = slack('3');
        store(&db, &mut c).await;

        for id in ["1", "2"] {
            let m = message(id, "hello");
            accept(&state, &c, m).await.expect("accept");
        }
        sqlx::query(
            "UPDATE croffle.channel_inbox SET accepted_at = now() - interval '1 hour' \
             WHERE message_id = '1'",
        )
        .execute(&db.pool)
        .await
        .expect("an hour later");
        c.config.users.clear();
        update(&db, &mut c).await;
        assert_eq!(
            next(&state, &c).await,
            Ok(true),
            "the second is taken and dropped"
        );
        assert_eq!(rows(&db).await, [row("1", Some("hello")), row("2", None)]);
        assert_eq!(
            next(&state, &c).await,
            Ok(false),
            "the first is too old to take"
        );
        sweep(&db.pool).await.expect("sweep");
        assert_eq!(rows(&db).await, [row("1", None), row("2", None)]);
        db.drop().await;
    }

    #[tokio::test]
    async fn a_change_drops_only_what_it_no_longer_allows() {
        let db = Database::create().await;
        let state = AppState::new(db.pool.clone());
        let mut c = slack('8');
        c.config.users.push("U0GONE".to_owned());
        store(&db, &mut c).await;
        let gone = Incoming {
            sender: "U0GONE".to_owned(),
            ..message("2", "private")
        };
        for m in [message("1", "hello"), gone] {
            accept(&state, &c, m).await.expect("accept");
        }
        c.config.users.pop();
        update(&db, &mut c).await;
        prune(&db.pool, &c).await.expect("prune");
        assert_eq!(rows(&db).await, [row("1", Some("hello")), row("2", None)]);
        db.drop().await;
    }

    #[tokio::test]
    async fn a_mention_over_the_rate_is_dropped_uncounted() {
        let db = Database::create().await;
        let state = AppState::new(db.pool.clone());
        let mut c = slack('4');
        c.config.rate = 1;
        store(&db, &mut c).await;
        for id in ["1", "2"] {
            let m = message(id, "hello");
            accept(&state, &c, m).await.expect("accept");
        }
        answered(&db, "1").await;
        assert_eq!(next(&state, &c).await, Ok(true));
        assert_eq!(rows(&db).await, [row("1", None), row("2", None)]);
        let counted: i64 =
            sqlx::query_scalar("SELECT count(counted_at) FROM croffle.channel_inbox")
                .fetch_one(&db.pool)
                .await
                .expect("count");
        assert_eq!(counted, 1);
        db.drop().await;
    }

    #[tokio::test]
    async fn talk_in_a_busy_room_leaves_the_places_to_questions() {
        let db = Database::create().await;
        let state = AppState::new(db.pool.clone());
        let mut c = slack('a');
        c.config.rules.retention = 3600;
        store(&db, &mut c).await;
        for n in 0..MAX_WAITING + 5 {
            let m = chatter(&format!("talk{n}"), None);
            accept(&state, &c, m).await.expect("accept");
        }
        accept(&state, &c, message("question", "help"))
            .await
            .expect("accept");
        assert_eq!(waiting(&db).await, ["question"]);
        let kept = background(&db).await;
        assert_eq!(
            kept.last().map(|(id, _)| id.as_str()),
            Some("talk104"),
            "the newest talk is there before any answer"
        );

        // Delivered again, it is not another message.
        accept(&state, &c, chatter("talk104", None))
            .await
            .expect("accept");
        assert_eq!(background(&db).await, kept);
        db.drop().await;
    }

    #[tokio::test]
    async fn what_may_follow_an_open_answer_waits_for_it() {
        let db = Database::create().await;
        let state = AppState::new(db.pool.clone());
        let mut c = slack('b');
        c.config.rules.threads = "after_mention".to_owned();
        c.config.rules.reply = "thread".to_owned();
        c.config.rules.retention = 3600;
        store(&db, &mut c).await;
        open(&state, &c);

        accept(&state, &c, message("10.1", "help"))
            .await
            .expect("accept");
        // In the thread the answer will open, in another one, in the room.
        for (id, thread) in [
            ("10.2", Some("10.1")),
            ("10.3", Some("9.1")),
            ("10.4", None),
        ] {
            accept(&state, &c, chatter(id, thread))
                .await
                .expect("accept");
        }
        assert_eq!(waiting(&db).await, ["10.1", "10.2"]);

        // The same once the first is being answered.
        sqlx::query("UPDATE croffle.channel_inbox SET message = NULL")
            .execute(&db.pool)
            .await
            .expect("claim");
        let answering = Answering::start(&state, &c.id, Arc::new(message("10.1", "help")));
        accept(&state, &c, chatter("10.5", Some("10.1")))
            .await
            .expect("accept");
        assert_eq!(waiting(&db).await, ["10.5"]);
        drop(answering);
        answered(&db, "10.5").await;
        // Nothing holds the thread: that answer failed.
        accept(&state, &c, chatter("10.6", Some("10.1")))
            .await
            .expect("accept");
        assert!(waiting(&db).await.is_empty());

        // Too many of them leave the rest of the places to questions.
        accept(&state, &c, message("11.1", "help"))
            .await
            .expect("accept");
        fill(&db, &c, MAX_WAITING / 2).await;
        accept(&state, &c, chatter("11.2", Some("11.1")))
            .await
            .expect("accept");
        accept(&state, &c, message("11.3", "help"))
            .await
            .expect("accept");
        let waiting = waiting(&db).await;
        assert!(!waiting.contains(&"11.2".to_owned()));
        assert!(waiting.contains(&"11.3".to_owned()));
        let kept = background(&db).await;
        assert!(kept.iter().any(|(id, _)| id == "11.2"), "still background");
        db.drop().await;
    }

    #[tokio::test]
    async fn one_user_cannot_use_up_the_rate_or_the_places() {
        let db = Database::create().await;
        let state = AppState::new(db.pool.clone());
        let mut c = slack('c');
        c.config.rate = 3;
        c.config.user_rate = 1;
        c.config.users.push("U0OTHER".to_owned());
        store(&db, &mut c).await;
        let other = |id: &str| Incoming {
            sender: "U0OTHER".to_owned(),
            ..message(id, "hello")
        };
        for m in [
            message("1", "hello"),
            message("2", "hello"),
            message("3", "hello"),
            other("4"),
        ] {
            accept(&state, &c, m).await.expect("accept");
        }
        assert_eq!(waiting(&db).await, ["1", "2", "4"]);

        answered(&db, "1").await;
        assert_eq!(next(&state, &c).await, Ok(true));
        assert_eq!(waiting(&db).await, ["4"], "the second is over the limit");
        let within = within_rate(&db.pool, &c, &other("4")).await;
        assert_eq!(within, Ok(true), "a dropped one costs nobody anything");
        answered(&db, "4").await;
        let within = within_rate(&db.pool, &c, &other("5")).await;
        assert_eq!(within, Ok(false));
        db.drop().await;
    }

    #[tokio::test]
    async fn without_a_limit_people_and_webhooks_are_always_answered() {
        let db = Database::create().await;
        let state = AppState::new(db.pool.clone());
        let mut c = slack('1');
        store(&db, &mut c).await;
        spent(&db, &c, USER, 25, 0).await;
        accept(&state, &c, message("1", "hello"))
            .await
            .expect("accept");
        assert_eq!(waiting(&db).await, ["1"]);
        let within = within_rate(&db.pool, &c, &message("1", "hello")).await;
        assert_eq!(within, Ok(true));

        let mut hook = connection('2', json!({ "provider": "incoming" }));
        store(&db, &mut hook).await;
        for n in 0..25 {
            let m = delivery(&format!("event{n}"), &format!(r#"{{"n":{n}}}"#));
            assert_eq!(accept(&state, &hook, m).await, Ok(()), "{n}");
        }
        db.drop().await;
    }

    #[tokio::test]
    async fn each_limit_counts_over_its_own_minutes() {
        let db = Database::create().await;
        let mut c = slack('2');
        (c.config.rate, c.config.rate_minutes) = (3, 60);
        (c.config.user_rate, c.config.user_rate_minutes) = (1, 10);
        store(&db, &mut c).await;
        let from = |sender: &str| Incoming {
            sender: sender.to_owned(),
            ..message("next", "hello")
        };
        let (user, other) = (from(USER), from("U0OTHER"));
        let within = async |m: &Incoming| within_rate(&db.pool, &c, m).await;

        spent(&db, &c, USER, 1, 11).await;
        assert_eq!(within(&user).await, Ok(true), "past its own 10 minutes");
        spent(&db, &c, USER, 1, 9).await;
        assert_eq!(within(&user).await, Ok(false), "within them");
        assert_eq!(within(&other).await, Ok(true), "that limit is of one user");

        spent(&db, &c, "U0THIRD", 1, 61).await;
        assert_eq!(within(&other).await, Ok(true), "past the hour of all");
        spent(&db, &c, "U0THIRD", 1, 59).await;
        assert_eq!(within(&other).await, Ok(false), "the third in the hour");
        db.drop().await;
    }

    /// The limit of one user may also count further back than that of all.
    #[tokio::test]
    async fn a_day_for_one_user_outlasts_the_minute_of_all() {
        let db = Database::create().await;
        let mut c = slack('3');
        c.config.rate = 1;
        (c.config.user_rate, c.config.user_rate_minutes) = (1, 1440);
        store(&db, &mut c).await;
        spent(&db, &c, USER, 1, 1439).await;
        sweep(&db.pool).await.expect("sweep");
        let user = message("next", "hello");
        assert_eq!(within_rate(&db.pool, &c, &user).await, Ok(false));
        let other = Incoming {
            sender: "U0OTHER".to_owned(),
            ..user.clone()
        };
        assert_eq!(within_rate(&db.pool, &c, &other).await, Ok(true));
        c.config.user_rate = 0;
        assert_eq!(within_rate(&db.pool, &c, &user).await, Ok(true));
        db.drop().await;
    }

    #[tokio::test]
    async fn a_bot_gets_five_answers_a_minute_without_any_limit() {
        let db = Database::create().await;
        let mut c = slack('4');
        // Of no meaning without a limit.
        (c.config.rate_minutes, c.config.user_rate_minutes) = (60, 60);
        store(&db, &mut c).await;
        let alert = Incoming {
            sender: "B0ALERT".to_owned(),
            bot: true,
            ..message("next", "resolved")
        };
        let hook = Incoming {
            sender: "B0HOOK".to_owned(),
            webhook: true,
            ..message("next", "resolved")
        };
        for m in [&alert, &hook] {
            spent(&db, &c, &m.sender, 5, 2).await;
            spent(&db, &c, &m.sender, 4, 0).await;
            assert_eq!(within_rate(&db.pool, &c, m).await, Ok(true));
            spent(&db, &c, &m.sender, 1, 0).await;
            assert_eq!(within_rate(&db.pool, &c, m).await, Ok(false));
        }
        let person = message("next", "hello");
        assert_eq!(within_rate(&db.pool, &c, &person).await, Ok(true));
        db.drop().await;
    }

    #[tokio::test]
    async fn bots_leave_half_of_everything_to_people() {
        let db = Database::create().await;
        let state = AppState::new(db.pool.clone());
        let mut c = slack('d');
        c.config.rate = 4;
        c.config.users.push("B0ALERT".to_owned());
        c.config.rules.read_bots = true;
        c.config.rules.answer_bots = true;
        store(&db, &mut c).await;
        let alert = |id: &str| Incoming {
            sender: "B0ALERT".to_owned(),
            bot: true,
            ..message(id, "resolved")
        };
        accept(&state, &c, alert("1")).await.expect("accept");
        accept(&state, &c, alert("2")).await.expect("accept");
        assert_eq!(waiting(&db).await, ["1", "2"]);
        for id in ["1", "2"] {
            let m = alert(id);
            assert_eq!(within_rate(&db.pool, &c, &m).await, Ok(true));
            answered(&db, id).await;
        }
        assert_eq!(within_rate(&db.pool, &c, &alert("3")).await, Ok(false));
        let person = message("4", "hello");
        assert_eq!(within_rate(&db.pool, &c, &person).await, Ok(true));

        fill(&db, &c, MAX_WAITING / 2).await;
        accept(&state, &c, alert("5")).await.expect("accept");
        accept(&state, &c, person).await.expect("accept");
        let waiting = waiting(&db).await;
        assert!(!waiting.contains(&"5".to_owned()));
        assert!(waiting.contains(&"4".to_owned()));
        db.drop().await;
    }

    #[tokio::test]
    async fn an_edit_changes_the_message_but_asks_for_nothing() {
        let db = Database::create().await;
        let state = AppState::new(db.pool.clone());
        let mut c = slack('e');
        c.config.users.push("U0OTHER".to_owned());
        c.config.rules.threads = "after_reply".to_owned();
        c.config.rules.keywords = vec!["deploy".to_owned()];
        c.config.rules.retention = 3600;
        c.config.rules.read_edits = true;
        store(&db, &mut c).await;
        let edit = |m: Incoming, text: &str| Incoming {
            text: text.to_owned(),
            edited: true,
            ..m
        };

        let question = Incoming {
            thread: Some("1.0".to_owned()),
            ..message("1.1", "is it down?")
        };
        let follow = chatter("1.2", Some("1.0"));
        let aside = chatter("1.3", None);
        for m in [&question, &follow, &aside] {
            accept(&state, &c, m.clone()).await.expect("accept");
        }
        assert_eq!(waiting(&db).await, ["1.1", "1.2"]);

        let stranger = Incoming {
            sender: "U0OTHER".to_owned(),
            ..question.clone()
        };
        let unmentioned = Incoming {
            mentioned: false,
            ..question
        };
        for m in [
            edit(stranger, "forged"),
            edit(chatter("9.9", None), "never seen"),
            edit(unmentioned, "is it still down?"),
            edit(follow, "deploy it"),
            edit(aside, "deploy resolved"),
        ] {
            accept(&state, &c, m).await.expect("accept");
        }
        assert_eq!(
            rows(&db).await,
            [
                row("1.1", Some("is it still down?")),
                row("1.2", None),
                row("1.3", None),
            ]
        );
        let kept = background(&db).await;
        assert_eq!(kept.len(), 2);
        assert!(kept.contains(&("1.2".to_owned(), "deploy it".to_owned())));
        assert!(kept.contains(&("1.3".to_owned(), "deploy resolved".to_owned())));

        // The waiting question is still one that can be answered.
        let Json(stored): Json<Value> = sqlx::query_scalar(
            "SELECT message FROM croffle.channel_inbox WHERE message IS NOT NULL",
        )
        .fetch_one(&db.pool)
        .await
        .expect("question");
        let question = Incoming::deserialize(stored).expect("message");
        let decision = policy::decide(&db.pool, &c, &question, true)
            .await
            .expect("decide");
        assert_eq!(decision.reason, "mention");
        db.drop().await;
    }

    /// Between its claim and its first record a message neither waits nor is
    /// part of a conversation, so an edit of it has to wait.
    #[tokio::test]
    async fn an_edit_of_a_message_just_taken_is_not_lost() {
        let db = Database::create().await;
        let state = AppState::new(db.pool.clone());
        let mut c = slack('0');
        c.config.rules.read_edits = true;
        c.config.rules.retention = 3600;
        store(&db, &mut c).await;
        open(&state, &c);
        let question = message("1", "is it down?");
        accept(&state, &c, question.clone()).await.expect("accept");
        let moving = moving(&state, &c).await;
        answered(&db, "1").await;

        let edit = Incoming {
            text: "resolved".to_owned(),
            edited: true,
            ..question.clone()
        };
        let mut late = Box::pin(accept(&state, &c, edit));
        let waited = time::timeout(Duration::from_millis(300), &mut late).await;
        assert!(waited.is_err(), "the edit did not wait");
        // Other messages come in meanwhile.
        accept(&state, &c, message("2", "hello"))
            .await
            .expect("accept");
        assert_eq!(waiting(&db).await, ["2"]);

        let mut tx = registry::pin(&db.pool, &c).await.expect("pin");
        kept::ambient(&mut tx, &c, &question).await.expect("store");
        tx.commit().await.expect("commit");
        drop(moving);
        late.await.expect("edit");
        assert_eq!(
            background(&db).await,
            [("1".to_owned(), "resolved".to_owned())]
        );
        db.drop().await;
    }

    /// Whoever is blocked while their message waits gets no answer, though
    /// their role meant nothing when it was accepted.
    #[tokio::test]
    async fn a_role_blocked_later_drops_what_its_members_wrote() {
        let db = Database::create().await;
        let state = AppState::new(db.pool.clone());
        let mut c = connection(
            'f',
            json!({
                "provider": "discord", "rooms": ["100"], "all_users": true,
                "rules": { "receive_only": false },
            }),
        );
        store(&db, &mut c).await;
        for (id, sender, role) in [("1", "7", "70"), ("2", "8", "80")] {
            let m = Incoming {
                room: "100".to_owned(),
                sender: sender.to_owned(),
                roles: vec![role.to_owned()],
                ..message(id, "hello")
            };
            accept(&state, &c, m).await.expect("accept");
        }
        assert_eq!(waiting(&db).await, ["1", "2"]);
        c.config.blocked_roles.push("70".to_owned());
        update(&db, &mut c).await;
        prune(&db.pool, &c).await.expect("prune");
        assert_eq!(waiting(&db).await, ["2"]);
        db.drop().await;
    }

    #[tokio::test]
    async fn a_draining_engine_leaves_messages_waiting() {
        let db = Database::create().await;
        let state = AppState::new(db.pool.clone());
        let mut c = slack('5');
        store(&db, &mut c).await;
        accept(&state, &c, message("1", "hello"))
            .await
            .expect("accept");
        state.drain().finish().await;
        assert_eq!(next(&state, &c).await, Ok(false));
        assert_eq!(rows(&db).await, [row("1", Some("hello"))]);
        db.drop().await;
    }

    #[tokio::test]
    async fn tasks_follow_the_stored_connections() {
        let db = Database::create().await;
        let state = AppState::new(db.pool.clone());
        let mut c = connection('6', json!({ "provider": "outgoing" }));
        store(&db, &mut c).await;
        let mut running = HashMap::new();
        let mut changes = state.changes.subscribe();
        assert_eq!(status(&state, &c.id), DISABLED);

        refresh(&state, &mut running).await.expect("start");
        assert_eq!(status(&state, &c.id), CONNECTED);
        assert_eq!(
            changes.try_recv(),
            Ok(croffle_proto::v1::RpcMethod::ChannelsGet)
        );
        let first = running[&c.id].task.id();
        refresh(&state, &mut running).await.expect("no change");
        assert_eq!(running[&c.id].task.id(), first, "started once");
        assert_eq!(
            changes.try_recv(),
            Err(tokio::sync::broadcast::error::TryRecvError::Empty)
        );

        update(&db, &mut c).await;
        refresh(&state, &mut running).await.expect("change");
        assert_eq!(running.len(), 1);
        assert_eq!(
            running[&c.id].task.id(),
            first,
            "policy reloaded without restarting"
        );
        assert_eq!(status(&state, &c.id), CONNECTED);

        // Revoking the sponsor changes no connection, but stops this one.
        state.auth.revoke(c.sponsor).await.expect("revoke");
        refresh(&state, &mut running).await.expect("revoked");
        assert!(running.is_empty());
        assert_eq!(status(&state, &c.id), DISABLED);
        db.drop().await;
    }

    #[tokio::test]
    async fn disabling_drops_the_waiting_messages() {
        let db = Database::create().await;
        let state = AppState::new(db.pool.clone());
        let mut c = slack('7');
        store(&db, &mut c).await;
        accept(&state, &c, message("1", "hello"))
            .await
            .expect("accept");
        c.config.enabled = false;
        update(&db, &mut c).await;
        let mut running = HashMap::new();
        refresh(&state, &mut running).await.expect("refresh");
        assert!(running.is_empty());
        assert_eq!(rows(&db).await, [row("1", None)]);
        db.drop().await;
    }

    #[tokio::test]
    async fn only_events_about_connections_count_as_a_change() {
        let db = Database::create().await;
        let device = db.pair().await;
        let events = crate::events::Events::new(db.pool.clone());
        let mut seen = 0;
        for (text, expected) in [("mcp.servers", false), ("channel_connections", true)] {
            let event = croffle_proto::v1::Event {
                kind: "settings_changed".to_owned(),
                text: text.to_owned(),
                ..croffle_proto::v1::Event::default()
            };
            events.append(device, event).await.expect("append");
            assert_eq!(changed(&db.pool, &mut seen).await, Ok(expected), "{text}");
        }
        assert_eq!(changed(&db.pool, &mut seen).await, Ok(false), "seen before");
        db.drop().await;
    }
}
