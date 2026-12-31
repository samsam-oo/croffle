//! croffle engine library: configuration, database, HTTP, pairing, the
//! shared event log, the settings registry, chat, the AI engine (vendor CLIs
//! with their own logins), the remote MCP servers bots may use, the MCP
//! endpoint outside apps may use, optional integration providers, per-bot
//! documents with local semantic search and idle review, the secret guard,
//! the engine's secret key and the keys derived from it, the node link with
//! the screen and browser viewers, the live screenshots of a chat, the
//! pictures of its messages, typed app RPC and bounded media upgrades, the
//! served web UI, and the opt-in outbound
//! integrations (linked chat channels, notifications, telemetry) used by
//! the `croffle-engine` binary and its tests.

pub mod accounts;
pub mod ai;
pub mod api;
mod approvals;
pub mod auth;
pub mod browser;
mod changes;
pub mod channels;
pub mod chat;
pub mod config;
mod connect;
pub mod db;
pub mod documents;
pub mod events;
pub mod federation;
mod files;
pub mod guard;
pub mod healthcheck;
mod home;
pub mod http;
mod images;
mod inbox;
pub mod ingress;
mod integrations;
mod keywords;
pub mod logging;
mod mcp;
pub mod node_wire;
pub mod nodes;
pub mod notifications;
pub mod outbound;
pub mod people;
pub mod risk;
pub mod rpc;
mod schedule_cron;
mod screenshots;
pub mod script;
pub mod secrets;
pub mod server;
mod services;
pub mod settings;
pub mod socket;
mod state;
pub mod telemetry;
#[cfg(test)]
mod test_database;
mod text;
pub(crate) mod usage;
pub mod user_agent;
pub(crate) mod vault;
pub mod viewer;
pub mod web;

/// Error crossing a module boundary. It carries a category only, never
/// request data, credentials, or driver messages, so it is always safe to
/// log and to show to a client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// Malformed or out-of-bounds input.
    Invalid,
    /// Missing, unknown, expired, used, or revoked credentials.
    Unauthorized,
    /// Authenticated, but not allowed to do this.
    Forbidden,
    /// A rate limit was hit.
    Limited,
    /// The request conflicts with the current state, for example an
    /// approval that was already decided.
    Conflict,
    /// A dependency (database, AI adapter) failed or timed out.
    Unavailable,
    /// An AI turn called its tools too often: a call refused for it, or the
    /// turn ended for it.
    Runaway,
}

impl Fault {
    /// Stable machine-readable code, used in HTTP bodies, protocol `Error`
    /// messages, and logs.
    pub fn code(self) -> &'static str {
        match self {
            Self::Invalid => "invalid",
            Self::Unauthorized => "unauthorized",
            Self::Forbidden => "forbidden",
            Self::Limited => "limited",
            Self::Conflict => "conflict",
            Self::Unavailable => "unavailable",
            Self::Runaway => "runaway",
        }
    }
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for Fault {}

/// Every driver error becomes [`Fault::Unavailable`]; its text, which can
/// quote parameters or row data, is dropped. Only the coarse category and
/// SQLSTATE are logged.
impl From<sqlx::Error> for Fault {
    fn from(err: sqlx::Error) -> Self {
        let failure = db::DbFailure::from_sqlx(&err);
        tracing::warn!(
            db.kind = failure.kind(),
            db.sqlstate = failure.sqlstate(),
            "database operation failed"
        );
        Self::Unavailable
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn database_errors_lose_their_text() {
        let fault = Fault::from(sqlx::Error::Protocol("secret-detail".into()));
        assert_eq!(fault, Fault::Unavailable);
        assert!(!format!("{fault} {fault:?}").contains("secret-detail"));
    }
}
