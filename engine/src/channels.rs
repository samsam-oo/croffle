//! Optional chat channels: Slack, Discord, and Telegram, each linked to
//! exactly one room and enabled only by its own environment variables.
//!
//! Every enabled channel needs `CROFFLE_CHANNEL_DEVICE`, the positive ID of
//! an active paired device that sponsors it: messages from the linked room
//! are stored as `channel` events in the default bot's session with that
//! device as actor, and the device is checked again for every message and
//! before every send. A revoked sponsor stops intake and sending.
//!
//! Incoming text is untrusted data. It is stored and shown, never executed,
//! decided on, or sent to the AI. A `channel` event's text is
//! `<platform> <message-id>\n<text>`, at most [`MAX_CHAT_TEXT_BYTES`]
//! bytes. Each message is stored once per platform, room, and message ID,
//! and a provider cursor advances only in the transaction that stored the
//! messages before it.
//!
//! Sending happens only through [`Channels::dispatch`] for a `/say` or
//! `/react` command an active device sent from the app, after the risk gate
//! in [`crate::chat`] allowed or an approval released it, and only to the
//! room it was requested for. Run a single engine instance with channels
//! enabled; a second one would hold a second provider session.

pub mod discord;
pub mod slack;
pub mod telegram;

use std::sync::Arc;
use std::time::{Duration, Instant};

use croffle_proto::{MAX_CHAT_TEXT_BYTES, v1};
use sqlx::PgPool;

use crate::Fault;
use crate::auth::{Auth, Kind};
use crate::events::{self, Events};
use crate::http::AppState;
use crate::risk;

/// Sponsoring device of every enabled channel.
pub const DEVICE_VAR: &str = "CROFFLE_CHANNEL_DEVICE";
/// Delay before reconnecting after a session ended.
pub const MIN_BACKOFF: Duration = Duration::from_secs(1);
/// Longest delay between reconnects.
pub const MAX_BACKOFF: Duration = Duration::from_secs(300);
/// A session that lasted this long resets the backoff.
const STABLE: Duration = Duration::from_secs(60);
const MAX_ROOM_BYTES: usize = 256;
const MAX_ID_BYTES: usize = 128;
const MAX_CURSOR_BYTES: usize = 256;

/// One message from the linked room. `id` is the provider's message ID.
pub struct Incoming {
    pub id: String,
    pub text: String,
}

/// An outbound command for the linked room. Its text is never logged.
#[derive(Clone, Copy)]
pub enum Command<'a> {
    Say(&'a str),
    React { message: &'a str, emoji: &'a str },
}

/// Durable intake for one platform and room.
#[async_trait::async_trait]
pub trait Sink: Send + Sync {
    /// The provider position stored by the last [`Sink::accept`], if any.
    async fn cursor(&self) -> Result<Option<String>, Fault>;
    /// Stores `message` unless it was stored before and moves the cursor to
    /// `next` (`None` keeps it), in one transaction. Acknowledge to the
    /// provider only after this returns `Ok`.
    async fn accept(&self, message: Option<Incoming>, next: Option<&str>) -> Result<(), Fault>;
}

/// A provider connection for one linked room.
#[async_trait::async_trait]
pub trait Adapter: Send + Sync {
    fn platform(&self) -> &'static str;
    fn room(&self) -> &str;
    /// Runs one connected session, handing messages from the room to `sink`
    /// oldest first, until the provider ends it (`Ok`) or it fails.
    async fn receive(&self, sink: &dyn Sink) -> Result<(), Fault>;
    /// Sends `command` to the linked room.
    async fn send(&self, command: Command<'_>) -> Result<(), Fault>;
}

/// The enabled channels and their sponsoring device. The default has none.
#[derive(Clone, Default)]
pub struct Channels {
    sponsor: i64,
    adapters: Vec<Arc<dyn Adapter>>,
}

impl Channels {
    /// Channels enabled by the environment. With none enabled the sponsor
    /// variable is ignored; with any enabled it must be a positive ID.
    pub fn configured(client: reqwest::Client) -> Result<Self, Fault> {
        let adapters: Vec<_> = [
            slack::configured(client.clone())?,
            discord::configured(client.clone())?,
            telegram::configured(client)?,
        ]
        .into_iter()
        .flatten()
        .collect();
        if adapters.is_empty() {
            return Ok(Self::default());
        }
        let sponsor = std::env::var(DEVICE_VAR)
            .map_err(|_| Fault::Invalid)?
            .parse()
            .map_err(|_| Fault::Invalid)?;
        let channels = Self::new(sponsor, adapters)?;
        for adapter in &channels.adapters {
            tracing::info!(channel = adapter.platform(), "channel enabled");
        }
        Ok(channels)
    }

    /// Channels for `adapters`, one per platform, sponsored by `sponsor`.
    pub fn new(sponsor: i64, adapters: Vec<Arc<dyn Adapter>>) -> Result<Self, Fault> {
        let mut seen = Vec::with_capacity(adapters.len());
        for adapter in &adapters {
            let platform = adapter.platform();
            let room = adapter.room();
            if sponsor <= 0
                || !risk::PLATFORMS.contains(&platform)
                || seen.contains(&platform)
                || room.is_empty()
                || room.len() > MAX_ROOM_BYTES
                || room.chars().any(char::is_control)
            {
                return Err(Fault::Invalid);
            }
            seen.push(platform);
        }
        Ok(Self { sponsor, adapters })
    }

    /// The linked room of `platform`, or `None` when it is not enabled.
    pub fn room(&self, platform: &str) -> Option<&str> {
        self.adapter(platform).map(|adapter| adapter.room())
    }

    /// Starts one background reader per enabled channel. Each reconnects
    /// with a backoff from [`MIN_BACKOFF`] to [`MAX_BACKOFF`].
    pub fn start(&self, state: AppState) {
        for adapter in &self.adapters {
            tokio::spawn(run(state.clone(), self.sponsor, Arc::clone(adapter)));
        }
    }

    /// Sends a `/say` or `/react` command from active device `device` to
    /// `room`, the room it was requested for. Call only once the risk gate
    /// allowed it or an approval released it.
    ///
    /// Malformed commands and reactions to messages not received from that
    /// room are `Invalid`; a platform that is not enabled is `Unavailable`;
    /// a linked room other than `room` is `Conflict`; an inactive sponsor is
    /// `Forbidden`. Returns a fixed summary, never provider data.
    pub async fn dispatch(
        &self,
        pool: &PgPool,
        device: i64,
        text: &str,
        room: &str,
    ) -> Result<String, Fault> {
        let request = risk::parse(text)?.ok_or(Fault::Invalid)?;
        let (platform, command) = match request.op {
            risk::Op::Say { platform, text } => (platform, Command::Say(text)),
            risk::Op::React {
                platform,
                message,
                emoji,
            } => (platform, Command::React { message, emoji }),
            _ => return Err(Fault::Invalid),
        };
        let adapter = self.adapter(platform).ok_or(Fault::Unavailable)?;
        if adapter.room() != room {
            return Err(Fault::Conflict);
        }
        let auth = Auth::new(pool.clone());
        auth.check(device, Kind::Device).await?;
        auth.check(self.sponsor, Kind::Device)
            .await
            .map_err(|_| Fault::Forbidden)?;
        let summary = match command {
            Command::Say(_) => "sent",
            Command::React { message, .. } => {
                let known: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM croffle.channel_messages \
                     WHERE platform = $1 AND room = $2 AND message_id = $3)",
                )
                .bind(platform)
                .bind(room)
                .bind(message)
                .fetch_one(pool)
                .await?;
                if !known {
                    return Err(Fault::Invalid);
                }
                "reacted"
            }
        };
        adapter.send(command).await?;
        Ok(summary.to_owned())
    }

    fn adapter(&self, platform: &str) -> Option<&Arc<dyn Adapter>> {
        self.adapters
            .iter()
            .find(|adapter| adapter.platform() == platform)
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
    state.chat.bootstrap(sponsor).await?;
    let (bot_id, session_id): (i64, i64) = sqlx::query_as(
        "SELECT b.id, s.id FROM croffle.bots b \
         JOIN croffle.sessions s ON s.bot_id = b.id WHERE b.is_default",
    )
    .fetch_one(&state.pool)
    .await?;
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
        let node: bool = sqlx::query_scalar(
            "SELECT kind = 'node' FROM croffle.devices \
             WHERE id = $1 AND revoked_at IS NULL FOR SHARE",
        )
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
                 VALUES ($1, $2, $3) ON CONFLICT (platform, room) \
                 DO UPDATE SET cursor = EXCLUDED.cursor, updated_at = now()",
            )
            .bind(self.platform)
            .bind(&self.room)
            .bind(next)
            .execute(&mut *tx)
            .await?;
        }
        if let Some(message) = &stored {
            let event = v1::Event {
                kind: "channel".to_owned(),
                bot_id: self.bot_id,
                session_id: self.session_id,
                text: event_text(self.platform, message),
                ..v1::Event::default()
            };
            events::append_in(&mut tx, self.sponsor, event).await?;
        }
        tx.commit().await?;
        if stored.is_some() {
            self.events.notify();
        }
        Ok(())
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_BYTES
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._:-".contains(&byte))
}

/// `<platform> <id>\n<text>`, with NUL (which the database refuses) replaced
/// and the text cut to fit [`MAX_CHAT_TEXT_BYTES`].
fn event_text(platform: &str, message: &Incoming) -> String {
    let mut text = format!("{platform} {}\n", message.id);
    let body = message.text.replace('\0', "\u{FFFD}");
    let budget = MAX_CHAT_TEXT_BYTES - text.len();
    text.push_str(&body[..body.floor_char_boundary(budget)]);
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_short_plain_tokens() {
        for id in ["1712345678.000100", "1234567890123456789", "42", "a-b_c:d"] {
            assert!(valid_id(id), "{id}");
        }
        for id in ["", "a b", "a\nb", "ü", &"1".repeat(MAX_ID_BYTES + 1)] {
            assert!(!valid_id(id), "{id:?}");
        }
    }

    #[test]
    fn event_text_is_bounded_and_storable() {
        let message = Incoming {
            id: "7".to_owned(),
            text: format!("a\0{}", "é".repeat(MAX_CHAT_TEXT_BYTES)),
        };
        let text = event_text("discord", &message);
        assert!(text.starts_with("discord 7\na\u{FFFD}é"));
        assert!(text.len() <= MAX_CHAT_TEXT_BYTES);
        assert!(!text.contains('\0'));
    }
}
