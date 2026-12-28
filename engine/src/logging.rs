//! Structured logging: one JSON object per line on stdout.
//!
//! `RUST_LOG` takes a single level for the engine's own events. Dependencies
//! are fixed at `warn`, so no setting can turn on driver statement or
//! connection tracing, and the HTTP, TLS, and WebSocket client crates are
//! off entirely, since their messages can quote provider URLs, which may
//! embed tokens. WebAuthn parser errors can include credential data, so
//! those crates are off too. The engine never logs credentials, request paths,
//! query strings, headers, or bodies; see `http` and `db::DbFailure`.

use std::ffi::OsString;

use tracing_subscriber::filter::{LevelFilter, Targets};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use crate::config::{ConfigError, read_var};

/// Name of the variable holding the engine log level (optional).
pub const RUST_LOG: &str = "RUST_LOG";
/// Engine level used when `RUST_LOG` is not set.
pub const DEFAULT_LEVEL: LevelFilter = LevelFilter::INFO;
/// Fixed level for every other crate.
pub const DEPENDENCY_LEVEL: LevelFilter = LevelFilter::WARN;
/// Crates whose events are never recorded.
const SILENCED: [&str; 7] = [
    "hyper",
    "hyper_util",
    "reqwest",
    "rustls",
    "tokio_tungstenite",
    "tungstenite",
    "webauthn_rs",
];

const LEVEL_MAX_LEN: usize = 8;

/// Reads the engine log level from the process environment.
pub fn level_from_env() -> Result<LevelFilter, ConfigError> {
    level_from_lookup(|name| std::env::var_os(name))
}

/// Reads the engine log level through `lookup`: one of `off`, `error`,
/// `warn`, `info`, `debug`, `trace`. Unset selects [`DEFAULT_LEVEL`];
/// anything else, including filter directives, is an error.
pub fn level_from_lookup(
    lookup: impl Fn(&str) -> Option<OsString>,
) -> Result<LevelFilter, ConfigError> {
    let Some(value) = read_var(lookup, RUST_LOG, LEVEL_MAX_LEN)? else {
        return Ok(DEFAULT_LEVEL);
    };
    match value.as_str() {
        "off" => Ok(LevelFilter::OFF),
        "error" => Ok(LevelFilter::ERROR),
        "warn" => Ok(LevelFilter::WARN),
        "info" => Ok(LevelFilter::INFO),
        "debug" => Ok(LevelFilter::DEBUG),
        "trace" => Ok(LevelFilter::TRACE),
        _ => Err(ConfigError::Invalid {
            name: RUST_LOG,
            reason: "expected one of off, error, warn, info, debug, trace",
        }),
    }
}

/// Installs the global JSON subscriber.
pub fn init(level: LevelFilter) {
    let targets = SILENCED.into_iter().fold(
        Targets::new()
            .with_default(DEPENDENCY_LEVEL)
            .with_target(env!("CARGO_CRATE_NAME"), level),
        |targets, name| targets.with_target(name, LevelFilter::OFF),
    );
    tracing_subscriber::fmt()
        .json()
        .flatten_event(true)
        .with_current_span(false)
        .with_span_list(false)
        .with_target(true)
        .with_writer(std::io::stdout)
        .finish()
        .with(targets)
        .init();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(value: Option<&str>) -> Result<LevelFilter, ConfigError> {
        level_from_lookup(|name| {
            assert_eq!(name, RUST_LOG);
            value.map(OsString::from)
        })
    }

    #[test]
    fn unset_level_defaults_to_info() {
        assert_eq!(level(None), Ok(LevelFilter::INFO));
    }

    #[test]
    fn plain_levels_are_accepted() {
        assert_eq!(level(Some("debug")), Ok(LevelFilter::DEBUG));
        assert_eq!(level(Some("off")), Ok(LevelFilter::OFF));
    }

    #[test]
    fn directives_and_unknown_values_fail_closed() {
        for value in ["", "DEBUG", "sqlx=trace", "info,sqlx=debug", "5", "verbose"] {
            let err = level(Some(value)).expect_err(value);
            assert_eq!(err.variable(), RUST_LOG, "{value:?}");
        }
    }
}
