//! What the handlers of AI accounts, models and settings share.

use std::ops::Deref;
use std::sync::Arc;

use futures_util::future::BoxFuture;

use super::Ai;
use super::login::Logins;
use crate::Fault;
use crate::config::ApprovalMode;
use crate::services::Services;

/// The chats, as far as work beside their turns depends on them.
pub trait Chats: Send + Sync {
    /// The approval mode of a bot without a stored policy.
    fn approval_default(&self) -> ApprovalMode;

    /// Whether a message of `session` waits or runs.
    fn queued_or_running(&self, session: i64) -> bool;

    /// Reserves an idle chat for in-place compaction. `Conflict` for one that
    /// is not.
    fn reserve(&self, session: i64) -> BoxFuture<'_, Result<Box<dyn Reserved>, Fault>>;
}

/// The right to the next turn of a chat, until released or dropped.
pub trait Reserved: Send + Sync {
    fn token(&self) -> i64;

    fn release(self: Box<Self>) -> BoxFuture<'static, ()>;
}

/// What these handlers use beside the services.
#[derive(Clone)]
pub struct AiState {
    pub services: Services,
    /// Runs the vendor CLIs of the AI account profiles.
    pub ai: Ai,
    /// In-progress AI account logins, held in memory only.
    pub logins: Logins,
    pub chats: Arc<dyn Chats>,
}

impl Deref for AiState {
    type Target = Services;

    fn deref(&self) -> &Services {
        &self.services
    }
}
