//! Engine configuration read from the process environment.
//!
//! Loading fails closed: a missing, empty, non-UTF-8, oversized, or malformed
//! value is an error and the engine refuses to start. Error messages name the
//! variable but never echo its value, because `DATABASE_URL` carries
//! credentials.

use std::ffi::OsString;
use std::fmt;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::str::FromStr;

use sqlx::postgres::PgConnectOptions;

use crate::ingress::IngressPolicy;
use crate::web::WebRoot;

/// Name of the variable holding the PostgreSQL connection URL (required).
pub const DATABASE_URL: &str = "DATABASE_URL";
/// Name of the variable holding the HTTP listen address (optional).
pub const BIND_ADDR: &str = "BIND_ADDR";
/// Listen address used when `BIND_ADDR` is not set: loopback only.
pub const DEFAULT_BIND_ADDR: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 3000);
/// Name of the variable holding the AI provider a fresh database starts
/// with (optional): `codex` or `claude`. Unset or empty, a fresh database
/// starts without a provider. Once stored, the default is changed in the
/// app, not here.
pub const AI: &str = "CROFFLE_AI";
/// Name of the variable choosing how actions the risk classifier gates are
/// decided for a bot without stored approvals (optional): `auto` (the
/// default) or `manual`. A bot's own approvals
/// ([`Approvals`](crate::settings::Approvals)) always win, and MCP server
/// setup by a bot without them is manual whatever this says. See
/// [`ApprovalMode`].
pub const APPROVAL_MODE: &str = "CROFFLE_APPROVAL_MODE";

const DATABASE_URL_MAX_LEN: usize = 4096;
const BIND_ADDR_MAX_LEN: usize = 64;
const AI_MAX_LEN: usize = 16;
const APPROVAL_MODE_MAX_LEN: usize = 16;
const APPLICATION_NAME: &str = "croffle-engine";

/// How the engine decides a new action the risk classifier gates, a schedule,
/// a skill activation, or a SOUL change. Either way every action is still
/// authenticated, parsed, validated, and bounded by node grants, the secret
/// guard, and revocation; only the extra decision differs. Pending approvals
/// stored earlier stay pending and are decided as before. Stored per bot
/// and kind of action in [`Approvals`](crate::settings::Approvals), as
/// `"auto"` or `"manual"`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ApprovalMode {
    /// Allowed like any other action, without a pending approval.
    #[default]
    Auto,
    /// Pending until an active device approves or denies it.
    Manual,
}

/// Validated engine configuration.
#[derive(Clone)]
pub struct Config {
    database: PgConnectOptions,
    bind_addr: SocketAddr,
    ingress: IngressPolicy,
    web_root: WebRoot,
    ai: &'static str,
    approval_mode: ApprovalMode,
}

impl Config {
    /// Reads the configuration from the process environment.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|name| std::env::var_os(name))
    }

    /// Reads the configuration through `lookup`, which returns the raw value
    /// of an environment variable or `None` when it is not set.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<OsString>) -> Result<Self, ConfigError> {
        let database = database_from_lookup(&lookup)?;
        let bind_addr = bind_addr_from_lookup(&lookup)?;
        let ingress = IngressPolicy::from_lookup(&lookup)?;
        let web_root = WebRoot::from_lookup(&lookup)?;
        let ai = ai_from_lookup(&lookup)?;
        let approval_mode = approval_mode_from_lookup(&lookup)?;
        Ok(Self {
            database,
            bind_addr,
            ingress,
            web_root,
            ai,
            approval_mode,
        })
    }

    /// Connection options for the engine's database.
    pub fn database(&self) -> &PgConnectOptions {
        &self.database
    }

    /// Address the HTTP server listens on.
    pub fn bind_addr(&self) -> SocketAddr {
        self.bind_addr
    }

    /// Admission policy for incoming requests.
    pub fn ingress(&self) -> &IngressPolicy {
        &self.ingress
    }

    /// Where the web UI is loaded from.
    pub fn web_root(&self) -> &WebRoot {
        &self.web_root
    }

    /// The AI provider a fresh database starts with: `codex`, `claude`, or
    /// empty for none.
    pub fn ai(&self) -> &'static str {
        self.ai
    }

    /// How gated actions of a bot without stored approvals are decided.
    pub fn approval_mode(&self) -> ApprovalMode {
        self.approval_mode
    }
}

impl fmt::Debug for Config {
    // `PgConnectOptions` derives `Debug` including the password, so it is
    // never printed here.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("database", &"<redacted>")
            .field("bind_addr", &self.bind_addr)
            .field("ingress", &self.ingress)
            .field("web_root", &self.web_root)
            .field("ai", &self.ai)
            .field("approval_mode", &self.approval_mode)
            .finish()
    }
}

/// Reads only `BIND_ADDR`, falling back to [`DEFAULT_BIND_ADDR`] when unset.
pub fn bind_addr_from_lookup(
    lookup: impl Fn(&str) -> Option<OsString>,
) -> Result<SocketAddr, ConfigError> {
    let Some(raw) = read_var(&lookup, BIND_ADDR, BIND_ADDR_MAX_LEN)? else {
        return Ok(DEFAULT_BIND_ADDR);
    };
    SocketAddr::from_str(&raw).map_err(|_| ConfigError::Invalid {
        name: BIND_ADDR,
        reason: "expected an IP address and port, for example 127.0.0.1:3000",
    })
}

/// Reads `CROFFLE_AI`: unlike other variables, an empty value means the
/// same as an unset one, no provider (`""`).
fn ai_from_lookup(lookup: impl Fn(&str) -> Option<OsString>) -> Result<&'static str, ConfigError> {
    if lookup(AI).is_none_or(|raw| raw.is_empty()) {
        return Ok("");
    }
    match read_var(&lookup, AI, AI_MAX_LEN)?.as_deref() {
        Some("codex") => Ok("codex"),
        Some("claude") => Ok("claude"),
        _ => Err(ConfigError::Invalid {
            name: AI,
            reason: "expected codex or claude, or empty for none",
        }),
    }
}

/// Reads `CROFFLE_APPROVAL_MODE`: unset is [`ApprovalMode::Auto`]; empty is
/// an error like any other set but unusable value.
fn approval_mode_from_lookup(
    lookup: impl Fn(&str) -> Option<OsString>,
) -> Result<ApprovalMode, ConfigError> {
    match read_var(&lookup, APPROVAL_MODE, APPROVAL_MODE_MAX_LEN)?.as_deref() {
        None | Some("auto") => Ok(ApprovalMode::Auto),
        Some("manual") => Ok(ApprovalMode::Manual),
        Some(_) => Err(ConfigError::Invalid {
            name: APPROVAL_MODE,
            reason: "expected auto or manual",
        }),
    }
}

fn database_from_lookup(
    lookup: impl Fn(&str) -> Option<OsString>,
) -> Result<PgConnectOptions, ConfigError> {
    let Some(raw) = read_var(&lookup, DATABASE_URL, DATABASE_URL_MAX_LEN)? else {
        return Err(ConfigError::Missing { name: DATABASE_URL });
    };
    if !(raw.starts_with("postgres://") || raw.starts_with("postgresql://")) {
        return Err(ConfigError::Invalid {
            name: DATABASE_URL,
            reason: "expected a postgres:// or postgresql:// URL",
        });
    }
    if raw.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(ConfigError::Invalid {
            name: DATABASE_URL,
            reason: "must not contain whitespace or control characters",
        });
    }
    // The parser's error text may quote parts of the URL, so it is dropped.
    let options = PgConnectOptions::from_str(&raw).map_err(|_| ConfigError::Invalid {
        name: DATABASE_URL,
        reason: "not a valid PostgreSQL connection URL",
    })?;
    if options.get_database().is_none_or(str::is_empty) {
        return Err(ConfigError::Invalid {
            name: DATABASE_URL,
            reason: "must name a database",
        });
    }
    if options.get_application_name().is_some() {
        Ok(options)
    } else {
        Ok(options.application_name(APPLICATION_NAME))
    }
}

/// Returns `Ok(None)` when the variable is unset; every other defect is an
/// error, including an empty value.
pub(crate) fn read_var(
    lookup: impl Fn(&str) -> Option<OsString>,
    name: &'static str,
    max_len: usize,
) -> Result<Option<String>, ConfigError> {
    let Some(raw) = lookup(name) else {
        return Ok(None);
    };
    if raw.is_empty() {
        return Err(ConfigError::Empty { name });
    }
    if raw.len() > max_len {
        return Err(ConfigError::TooLong { name, max_len });
    }
    raw.into_string()
        .map(Some)
        .map_err(|_| ConfigError::NotUnicode { name })
}

/// Configuration error. Never contains the offending value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    Missing {
        name: &'static str,
    },
    Empty {
        name: &'static str,
    },
    NotUnicode {
        name: &'static str,
    },
    TooLong {
        name: &'static str,
        max_len: usize,
    },
    Invalid {
        name: &'static str,
        reason: &'static str,
    },
}

impl ConfigError {
    /// Environment variable the error refers to.
    pub fn variable(&self) -> &'static str {
        match self {
            Self::Missing { name }
            | Self::Empty { name }
            | Self::NotUnicode { name }
            | Self::TooLong { name, .. }
            | Self::Invalid { name, .. } => name,
        }
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing { name } => write!(f, "{name} is required but not set"),
            Self::Empty { name } => write!(f, "{name} is set but empty"),
            Self::NotUnicode { name } => write!(f, "{name} is not valid UTF-8"),
            Self::TooLong { name, max_len } => {
                write!(f, "{name} is longer than {max_len} bytes")
            }
            Self::Invalid { name, reason } => write!(f, "{name} is invalid: {reason}"),
        }
    }
}

impl std::error::Error for ConfigError {}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::Path;

    use super::*;

    const SECRET: &str = "pl4ceholder-pass";

    fn try_load(vars: &[(&str, &str)]) -> Result<Config, ConfigError> {
        let vars: HashMap<&str, OsString> =
            vars.iter().map(|(k, v)| (*k, OsString::from(*v))).collect();
        Config::from_lookup(|name| vars.get(name).cloned())
    }

    fn load(vars: &[(&str, &str)]) -> Config {
        try_load(vars).expect("test configuration is valid")
    }

    fn load_err(vars: &[(&str, &str)]) -> ConfigError {
        try_load(vars).expect_err("test configuration is invalid")
    }

    fn addr(literal: &str) -> SocketAddr {
        literal.parse().expect("test address literal is valid")
    }

    fn db_url() -> String {
        format!("postgres://croffle_engine:{SECRET}@db.example.com:5432/croffle")
    }

    #[test]
    fn minimal_config_uses_loopback_default() {
        let config = load(&[(DATABASE_URL, &db_url())]);
        assert_eq!(config.bind_addr(), addr("127.0.0.1:3000"));
        let db = config.database();
        assert_eq!(db.get_host(), "db.example.com");
        assert_eq!(db.get_username(), "croffle_engine");
        assert_eq!(db.get_database(), Some("croffle"));
        assert_eq!(db.get_application_name(), Some("croffle-engine"));
    }

    #[test]
    fn explicit_application_name_is_kept() {
        let url = format!("{}?application_name=custom", db_url());
        let config = load(&[(DATABASE_URL, &url)]);
        assert_eq!(config.database().get_application_name(), Some("custom"));
    }

    #[test]
    fn postgresql_scheme_is_accepted() {
        let url = db_url().replacen("postgres://", "postgresql://", 1);
        assert!(try_load(&[(DATABASE_URL, &url)]).is_ok());
    }

    #[test]
    fn unix_socket_via_host_parameter() {
        let url = "postgres://croffle@localhost/croffle_test?host=/tmp/croffle-pg.abc/socket";
        let config = load(&[(DATABASE_URL, url)]);
        let db = config.database();
        assert_eq!(
            db.get_socket().map(|p| p.as_path()),
            Some(Path::new("/tmp/croffle-pg.abc/socket"))
        );
        assert_eq!(db.get_database(), Some("croffle_test"));
    }

    #[test]
    fn unix_socket_via_encoded_host() {
        let url = "postgresql://croffle@%2Fvar%2Frun%2Fpostgresql/croffle";
        let config = load(&[(DATABASE_URL, url)]);
        assert_eq!(
            config.database().get_socket().map(|p| p.as_path()),
            Some(Path::new("/var/run/postgresql"))
        );
    }

    #[test]
    fn explicit_bind_addr_ipv4_and_ipv6() {
        let config = load(&[(DATABASE_URL, &db_url()), (BIND_ADDR, "0.0.0.0:8080")]);
        assert_eq!(config.bind_addr(), addr("0.0.0.0:8080"));
        let config = load(&[(DATABASE_URL, &db_url()), (BIND_ADDR, "[::1]:3001")]);
        assert_eq!(config.bind_addr(), addr("[::1]:3001"));
    }

    #[test]
    fn missing_database_url_fails() {
        assert_eq!(load_err(&[]), ConfigError::Missing { name: DATABASE_URL });
    }

    #[test]
    fn empty_values_fail_instead_of_defaulting() {
        assert_eq!(
            load_err(&[(DATABASE_URL, "")]),
            ConfigError::Empty { name: DATABASE_URL }
        );
        assert_eq!(
            load_err(&[(DATABASE_URL, &db_url()), (BIND_ADDR, "")]),
            ConfigError::Empty { name: BIND_ADDR }
        );
    }

    #[test]
    fn rejected_database_urls_never_echo_the_value() {
        let long = format!("{}?application_name={}", db_url(), "a".repeat(5000));
        let cases = [
            format!("mysql://u:{SECRET}@db.example.com/croffle"),
            format!("POSTGRES://u:{SECRET}@db.example.com/croffle"),
            format!("u:{SECRET}@db.example.com/croffle"),
            format!(" postgres://u:{SECRET}@db.example.com/croffle"),
            format!("postgres://u:{SECRET}@db.example.com/croffle\n"),
            format!("postgres://u:{SECRET}@db.example.com:notaport/croffle"),
            format!("postgres://u:{SECRET}@db.example.com/croffle?sslmode=bogus"),
            format!("postgres://u:{SECRET}@db.example.com"),
            format!("postgres://u:{SECRET}@db.example.com/"),
            long,
        ];
        for url in cases {
            let err = load_err(&[(DATABASE_URL, &url)]);
            assert_eq!(err.variable(), DATABASE_URL, "{url}");
            let shown = format!("{err} {err:?}");
            assert!(!shown.contains(SECRET), "error leaks the value: {shown}");
            assert!(
                !shown.contains("db.example.com"),
                "error leaks the value: {shown}"
            );
        }
    }

    #[test]
    fn invalid_bind_addrs_fail() {
        for bad in [
            "localhost:3000",
            "127.0.0.1",
            ":3000",
            "127.0.0.1:65536",
            "127.0.0.1:3000 ",
            "http://127.0.0.1:3000",
        ] {
            let err = load_err(&[(DATABASE_URL, &db_url()), (BIND_ADDR, bad)]);
            assert!(
                matches!(
                    err,
                    ConfigError::Invalid {
                        name: BIND_ADDR,
                        ..
                    }
                ),
                "{bad}: {err:?}"
            );
        }
        let long = "1".repeat(BIND_ADDR_MAX_LEN + 1);
        assert_eq!(
            load_err(&[(DATABASE_URL, &db_url()), (BIND_ADDR, &long)]),
            ConfigError::TooLong {
                name: BIND_ADDR,
                max_len: BIND_ADDR_MAX_LEN
            }
        );
    }

    #[cfg(unix)]
    #[test]
    fn non_utf8_values_fail() {
        use std::os::unix::ffi::OsStringExt;
        let bad = OsString::from_vec(vec![b'p', 0xff, b'q']);
        let err = Config::from_lookup(|name| (name == DATABASE_URL).then(|| bad.clone()))
            .expect_err("non-UTF-8 DATABASE_URL must be rejected");
        assert_eq!(err, ConfigError::NotUnicode { name: DATABASE_URL });
    }

    #[test]
    fn debug_output_redacts_credentials() {
        let key = "5ec2e7".repeat(10) + "abcd";
        let config = load(&[(DATABASE_URL, &db_url()), (crate::ingress::PROXY_KEY, &key)]);
        assert!(config.ingress().trusts_proxy());
        let shown = format!("{config:?}");
        assert!(!shown.contains(SECRET), "{shown}");
        assert!(!shown.contains("5ec2e7"), "{shown}");
        assert!(shown.contains("127.0.0.1:3000"), "{shown}");
    }

    #[test]
    fn invalid_ingress_settings_fail_startup() {
        let err = load_err(&[
            (DATABASE_URL, &db_url()),
            (crate::ingress::ALLOW_PUBLIC, "true"),
        ]);
        assert_eq!(err.variable(), crate::ingress::ALLOW_PUBLIC);
        let err = load_err(&[
            (DATABASE_URL, &db_url()),
            (crate::ingress::PROXY_KEY, "not-a-key"),
        ]);
        assert_eq!(err.variable(), crate::ingress::PROXY_KEY);
    }

    #[test]
    fn ai_names_only_the_initial_provider() {
        assert_eq!(load(&[(DATABASE_URL, &db_url())]).ai(), "");
        for provider in ["", "codex", "claude"] {
            assert_eq!(
                load(&[(DATABASE_URL, &db_url()), (AI, provider)]).ai(),
                provider
            );
        }
        for bad in ["echo", "Codex", "codex ", " ", "openai", SECRET] {
            let err = load_err(&[(DATABASE_URL, &db_url()), (AI, bad)]);
            assert_eq!(err.variable(), AI, "{bad}");
            assert!(!format!("{err} {err:?}").contains(SECRET), "{err:?}");
        }
    }

    #[test]
    fn approval_mode_defaults_to_auto() {
        assert_eq!(
            load(&[(DATABASE_URL, &db_url())]).approval_mode(),
            ApprovalMode::Auto
        );
        for (raw, mode) in [
            ("auto", ApprovalMode::Auto),
            ("manual", ApprovalMode::Manual),
        ] {
            assert_eq!(
                load(&[(DATABASE_URL, &db_url()), (APPROVAL_MODE, raw)]).approval_mode(),
                mode
            );
        }
    }

    #[test]
    fn invalid_approval_modes_fail() {
        assert_eq!(
            load_err(&[(DATABASE_URL, &db_url()), (APPROVAL_MODE, "")]),
            ConfigError::Empty {
                name: APPROVAL_MODE
            }
        );
        for bad in ["Auto", "MANUAL", "auto ", " ", "off", "allow", SECRET] {
            let err = load_err(&[(DATABASE_URL, &db_url()), (APPROVAL_MODE, bad)]);
            assert_eq!(err.variable(), APPROVAL_MODE, "{bad}");
            assert!(!format!("{err} {err:?}").contains(SECRET), "{err:?}");
        }
        let long = "a".repeat(APPROVAL_MODE_MAX_LEN + 1);
        assert_eq!(
            load_err(&[(DATABASE_URL, &db_url()), (APPROVAL_MODE, &long)]),
            ConfigError::TooLong {
                name: APPROVAL_MODE,
                max_len: APPROVAL_MODE_MAX_LEN
            }
        );
    }

    #[test]
    fn bind_addr_alone_does_not_need_database_url() {
        assert_eq!(bind_addr_from_lookup(|_| None), Ok(DEFAULT_BIND_ADDR));
        let parsed = bind_addr_from_lookup(|name| {
            (name == BIND_ADDR).then(|| OsString::from("0.0.0.0:4000"))
        });
        assert_eq!(parsed, Ok(addr("0.0.0.0:4000")));
    }
}
