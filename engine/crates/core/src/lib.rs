//! The base of the croffle engine: configuration, the database with its
//! migrations, accounts and devices, the event log, the settings registry,
//! the secret guard and the risk classifier, the wire frames of nodes, and
//! what every HTTP and RPC operation answers. The other engine crates build
//! on it; it knows none of them.

pub mod accounts;
pub mod api;
pub mod approvals;
pub mod auth;
pub mod changes;
pub mod config;
pub mod db;
pub mod drain;
pub mod events;
pub mod guard;
pub mod home;
pub mod hosts;
pub mod http;
pub mod images;
pub mod ingress;
pub mod json;
pub mod keywords;
pub mod node_wire;
pub mod outbound;
pub mod risk;
pub mod schedule_cron;
pub mod server;
pub mod settings;
pub mod state;
#[cfg(any(test, feature = "testing"))]
pub mod test_database;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod text;
pub mod user_agent;
pub mod usage {
    pub mod prices;
}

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
