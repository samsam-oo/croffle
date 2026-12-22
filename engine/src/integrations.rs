//! Optional integration providers and the app accounts connected through
//! them.
//!
//! A [`Profile`] is one named credential of a provider built into the
//! engine (only [`COMPOSIO`] so far); an [`Account`] is one app account
//! connected through it, by a sign-in made here or as a connection its
//! project already had, and assigned to bots on its own. [`registry`] stores
//! both, [`vault`] a profile's API key, [`provider`] talks to the provider,
//! [`choices`] holds a chat's choice between accounts of one app, and
//! [`api`] serves Settings. Without a profile nothing here does anything.

pub(crate) mod api;
pub(crate) mod choices;
pub(crate) mod provider;
pub(crate) mod registry;
#[cfg(test)]
mod tests;
pub(crate) mod vault;

use serde::Serialize;

/// The provider of a Composio profile.
pub(crate) const COMPOSIO: &str = "composio";
/// Status of an account that can be used.
pub(crate) const CONNECTED: &str = "connected";
/// Status of an account that needs a new sign-in.
pub(crate) const RECONNECT: &str = "reconnect";
/// Status of an account disconnected here but not confirmed as deleted at
/// the provider: assigned to no bot, and only to be removed.
pub(crate) const REVOCATION_FAILED: &str = "revocation_failed";

/// One named credential of a provider. Serializes without internals.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, sqlx::FromRow)]
pub(crate) struct Profile {
    /// 32 random lowercase hex digits.
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) provider: String,
    /// 64 random lowercase hex digits, new with every key.
    #[serde(skip)]
    pub(crate) generation: String,
    /// The opaque user, at the provider, of every sign-in made through this
    /// profile; never changes.
    #[serde(skip)]
    pub(crate) user_id: String,
}

/// One connected app account. Serializes without internals.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, sqlx::FromRow)]
pub(crate) struct Account {
    /// `app_` and 32 random lowercase hex digits, so never an MCP server's.
    pub(crate) id: String,
    pub(crate) profile_id: String,
    /// The app's lowercase key, the same for every provider.
    pub(crate) app: String,
    /// Unique per app, without regard to case.
    pub(crate) label: String,
    /// Who the provider says signed in, if it does.
    pub(crate) identity: Option<String>,
    /// [`CONNECTED`], [`RECONNECT`], or [`REVOCATION_FAILED`].
    pub(crate) status: String,
    /// The bots that may use it, ascending; `None` is every bot.
    pub(crate) bot_ids: Option<Vec<i64>>,
    /// Bots for which this account is all that is left of several and not
    /// confirmed by the user yet, ascending.
    pub(crate) confirm_bot_ids: Vec<i64>,
    /// 64 random lowercase hex digits, new with every sign-in and every
    /// change of its bots.
    #[serde(skip)]
    pub(crate) generation: String,
    /// The provider's ID of the connection.
    #[serde(skip)]
    pub(crate) connection_id: String,
    /// The provider's user an imported connection is used as, checked when
    /// it was added; `None` for a sign-in made here. An imported connection
    /// is managed at the provider: never signed in to again, revoked, or
    /// deleted from here.
    #[serde(skip)]
    pub(crate) import_user_id: Option<String>,
}

impl Account {
    /// Whether `bot` may use the account, whatever its status.
    pub(crate) fn assigned(&self, bot: i64) -> bool {
        self.bot_ids
            .as_ref()
            .is_none_or(|bots| bots.binary_search(&bot).is_ok())
    }
}

/// An account with the profile it is reached through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    pub(crate) profile: Profile,
    pub(crate) account: Account,
}
