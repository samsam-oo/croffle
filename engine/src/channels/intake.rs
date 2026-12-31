//! Runs the linked channels: what their adapters receive becomes `channel`
//! events of the default bot, and managed connections are supervised
//! ([`super::runtime`]).

use std::sync::Arc;
use std::time::{Duration, Instant};

use croffle_proto::v1;
use tokio::task::JoinSet;

use super::{
    Adapter, Channels, Incoming, MAX_BACKOFF, MAX_CURSOR_BYTES, MIN_BACKOFF, STABLE, Sink,
    event_text, runtime, valid_id,
};
use crate::Fault;
use crate::auth::Kind;
use crate::db::PgPool;
use crate::events::{self, Events};
use crate::http::AppState;

/// Receiving through [`Channels`].
pub trait Intake {
    fn start(&self, state: AppState);
    fn workers(&self, state: AppState, tasks: &mut JoinSet<()>);
}

impl Intake for Channels {
    /// Starts one background reader per enabled channel, each reconnecting
    /// with a backoff from [`MIN_BACKOFF`] to [`MAX_BACKOFF`], and the
    /// managed connections. Call once.
    fn start(&self, state: AppState) {
        let mut tasks = JoinSet::new();
        self.workers(state, &mut tasks);
        tasks.detach_all();
    }

    /// Keep all readers under the lifetime of their workspace.
    fn workers(&self, state: AppState, tasks: &mut JoinSet<()>) {
        for adapter in &self.adapters {
            tasks.spawn(run(state.clone(), self.sponsor, Arc::clone(adapter)));
        }
        tasks.spawn(runtime::supervise(state));
    }
}

/// Keeps one channel connected for the life of the engine.
async fn run(state: AppState, sponsor: i64, adapter: Arc<dyn Adapter>) {
    let channel = adapter.platform();
    let mut delay = MIN_BACKOFF;
    loop {
        let started = Instant::now();
        match session(&state, sponsor, adapter.as_ref()).await {
            Ok(()) => tracing::info!(channel, "channel session ended"),
            Err(fault) => tracing::warn!(channel, fault = %fault, "channel session failed"),
        }
        if started.elapsed() >= STABLE {
            delay = MIN_BACKOFF;
        }
        tokio::time::sleep(delay).await;
        delay = (delay * 2).min(MAX_BACKOFF);
    }
}

async fn session(state: &AppState, sponsor: i64, adapter: &dyn Adapter) -> Result<(), Fault> {
    let (bot_id, session_id) = loop {
        // Subscribe before looking so a concurrent creation cannot be missed.
        let mut wake = state.events.subscribe();
        state.auth.check(sponsor, Kind::Device).await?;
        if let Some(target) = sqlx::query_as::<_, (i64, i64)>(
            "SELECT b.id, s.id FROM croffle.bots b \
             JOIN croffle.sessions s ON s.bot_id = b.id AND s.is_primary \
             ORDER BY b.is_default DESC NULLS LAST, b.id LIMIT 1",
        )
        .fetch_optional(&state.pool)
        .await?
        {
            break target;
        }
        // Other engine instances don't wake us. Don't open a provider
        // session or advance its cursor until there is a destination.
        let _ = tokio::time::timeout(Duration::from_secs(30), wake.recv()).await;
    };
    let store = Store {
        pool: state.pool.clone(),
        events: state.events.clone(),
        platform: adapter.platform(),
        room: adapter.room().to_owned(),
        sponsor,
        bot_id,
        session_id,
    };
    adapter.receive(&store).await
}

/// [`Sink`] backed by the database for one platform and room.
struct Store {
    pool: PgPool,
    events: Events,
    platform: &'static str,
    room: String,
    sponsor: i64,
    bot_id: i64,
    session_id: i64,
}

#[async_trait::async_trait]
impl Sink for Store {
    async fn cursor(&self) -> Result<Option<String>, Fault> {
        Ok(sqlx::query_scalar(
            "SELECT cursor FROM croffle.channel_cursors WHERE platform = $1 AND room = $2",
        )
        .bind(self.platform)
        .bind(&self.room)
        .fetch_optional(&self.pool)
        .await?)
    }

    async fn accept(&self, message: Option<Incoming>, next: Option<&str>) -> Result<(), Fault> {
        if next.is_some_and(|next| {
            next.is_empty() || next.len() > MAX_CURSOR_BYTES || next.chars().any(char::is_control)
        }) {
            return Err(Fault::Invalid);
        }
        let mut tx = self.pool.begin().await?;
        // The share lock holds off a revocation until this commits.
        let node: bool =
            sqlx::query_scalar("SELECT kind = 'node' FROM croffle.devices WHERE id = $1 FOR SHARE")
                .bind(self.sponsor)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or(Fault::Unauthorized)?;
        if node {
            return Err(Fault::Forbidden);
        }
        let mut stored = None;
        if let Some(message) = message {
            if valid_id(&message.id) {
                let fresh = sqlx::query(
                    "INSERT INTO croffle.channel_messages (platform, room, message_id) \
                     VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
                )
                .bind(self.platform)
                .bind(&self.room)
                .bind(&message.id)
                .execute(&mut *tx)
                .await?
                .rows_affected()
                    == 1;
                stored = fresh.then_some(message);
            } else {
                // Skipped rather than failed, so it cannot stall the room.
                tracing::warn!(
                    channel = self.platform,
                    "channel message without a usable id"
                );
            }
        }
        if let Some(next) = next {
            sqlx::query(
                "INSERT INTO croffle.channel_cursors (platform, room, cursor) \
                 VALUES ($1, $2, $3) ON CONFLICT (workspace_id, platform, room) \
                 DO UPDATE SET cursor = EXCLUDED.cursor, updated_at = now()",
            )
            .bind(self.platform)
            .bind(&self.room)
            .bind(next)
            .execute(&mut *tx)
            .await?;
        }
        if let Some(message) = &stored {
            // An environment-configured adapter may outlive its target.
            // Roll back intake and reconnect rather than advance its cursor.
            sqlx::query("SELECT 1 FROM croffle.sessions WHERE id = $1 FOR KEY SHARE")
                .bind(self.session_id)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or(Fault::Conflict)?;
            let event = v1::Event {
                kind: "channel".to_owned(),
                bot_id: self.bot_id,
                session_id: self.session_id,
                text: event_text(self.platform, message),
                ..v1::Event::default()
            };
            let event = events::append_in(&mut tx, self.sponsor, event).await?;
            sqlx::query(
                "UPDATE croffle.channel_messages SET event_cursor = $4 \
                 WHERE platform = $1 AND room = $2 AND message_id = $3",
            )
            .bind(self.platform)
            .bind(&self.room)
            .bind(&message.id)
            .bind(event.cursor)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        if stored.is_some() {
            self.events.notify();
        }
        Ok(())
    }
}
