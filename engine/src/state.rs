//! What every operation of one workspace works with.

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
    pub(crate) device: Option<i64>,
    pub(crate) accounts: Accounts,
    pub(crate) pool: PgPool,
    pub(crate) auth: Auth,
    pub(crate) events: Events,
    /// Workspace-local resource invalidations shared by all app sessions.
    pub(crate) changes: Changes,
}

impl Base {
    pub(crate) fn new(pool: PgPool, accounts: Accounts) -> Self {
        let changes = Changes::default();
        Self {
            device: None,
            events: Events::with_changes(pool.clone(), changes.clone()),
            auth: Auth::for_account(pool.clone(), accounts.clone()),
            accounts,
            changes,
            pool,
        }
    }
}
