//! What every operation of one workspace works with.

use std::sync::Arc;

use tokio::sync::Semaphore;

use crate::accounts::Accounts;
use crate::auth::Auth;
use crate::changes::Changes;
use crate::db::PgPool;
use crate::events::Events;

/// The account, database and event log of one workspace, and the device an
/// operation runs for. Cheap to clone.
#[derive(Clone)]
pub struct Base {
    /// The device the engine itself acts for; set only for an operation it
    /// runs without a key.
    pub device: Option<i64>,
    pub accounts: Accounts,
    pub pool: PgPool,
    pub auth: Auth,
    pub events: Events,
    /// Installation-wide work admission and transport shutdown.
    pub drain: crate::drain::Drain,
    /// Workspace-local resource invalidations shared by all app sessions.
    pub changes: Changes,
    /// Retained chunked RPC arguments, shared by this workspace's sessions.
    pub rpc_arguments: Arc<Semaphore>,
    /// Partial chat-file uploads, shared by this workspace's sessions.
    pub rpc_uploads: Arc<Semaphore>,
}

impl Base {
    pub fn new(pool: PgPool, accounts: Accounts) -> Self {
        let changes = Changes::default();
        Self {
            device: None,
            events: Events::with_changes(pool.clone(), changes.clone()),
            auth: Auth::for_account(pool.clone(), accounts.clone()),
            accounts,
            changes,
            drain: crate::drain::Drain::default(),
            rpc_arguments: Arc::new(Semaphore::new(64 * 1024 * 1024)),
            rpc_uploads: Arc::new(Semaphore::new(6)),
            pool,
        }
    }
}
