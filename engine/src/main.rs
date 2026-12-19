//! `croffle-engine` binary.
//!
//! - no arguments: run the engine (load the web UI from `CROFFLE_WEB_ROOT`
//!   or `web/dist` when present, connect to PostgreSQL, apply migrations,
//!   configure the opt-in channels, hosted push, and telemetry from the
//!   environment (refusing to start when one is set but invalid), serve
//!   HTTP until SIGTERM or Ctrl-C);
//! - `healthcheck`: probe `/healthz` on the local engine and exit 0 only if
//!   it reports ready;
//! - operator commands, which work on the database named by `DATABASE_URL`
//!   (applying pending migrations first) and never go through HTTP:
//!   - `pair <device|node> <base-url>`: issue a single-use pairing token and
//!     print the pairing link `<origin>/#pair=<token>` on stdout. The token
//!     sits in the URL fragment, which browsers never send to a server.
//!     Plain `http` is accepted only for `localhost` and loopback, private,
//!     or link-local IP addresses; any other host needs `https`;
//!   - `devices`: list paired devices and nodes as `<id> <kind>
//!     <active|revoked>`, without key material;
//!   - `revoke <id>`: revoke a device or node;
//!   - `grant <id> <scopes>`: set the scopes of a paired, active node to a
//!     comma-separated set of `shell`, `files`, and `screen`, or `none` to
//!     withdraw them all. A connected node is disconnected and picks up the
//!     new grant when it reconnects. Paired devices can grant in the app too;
//!     either way the node's own configured scopes still bound what it does;
//!   - `import <codex|claude>`: store an AI account credential read from
//!     stdin (never from arguments, which other local users can see).
//!
//! Exit codes: 0 success, 1 failure, 2 usage error.

use std::ffi::OsString;
use std::net::IpAddr;
use std::process::ExitCode;
use std::sync::Arc;

use croffle_engine::Fault;
use croffle_engine::auth::{Auth, Kind};
use croffle_engine::channels::Channels;
use croffle_engine::config::{self, Config};
use croffle_engine::hosted::Hosted;
use croffle_engine::telemetry::Telemetry;
use croffle_engine::{ai, db, healthcheck, http, logging, node_wire, nodes, outbound, server, web};
use sqlx::PgPool;
use tokio::io::AsyncReadExt as _;
use tokio::net::TcpListener;
use url::{Host, Url};
use zeroize::Zeroizing;

const USAGE: &str = "usage: croffle-engine [healthcheck | pair <device|node> <base-url> | devices | revoke <id> | grant <id> <shell,files,screen|none> | import <codex|claude>]";

/// An operator command run against the database.
enum Operation {
    Pair { kind: Kind, origin: String },
    Devices,
    Revoke(i64),
    Grant { node: i64, scopes: u32 },
    Import(&'static str),
}

enum Command {
    Run,
    Healthcheck,
    Operate(Operation),
}

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match parse(&args) {
        Ok(Command::Run) => run().await,
        Ok(Command::Healthcheck) => run_healthcheck().await,
        Ok(Command::Operate(operation)) => operate(operation).await,
        Err(problem) => {
            if let Some(problem) = problem {
                eprintln!("croffle-engine: {problem}");
            }
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

/// Parses the arguments; `Err` carries an optional explanation that never
/// repeats the argument itself.
fn parse(args: &[OsString]) -> Result<Command, Option<&'static str>> {
    let args: Vec<&str> = args
        .iter()
        .map(|arg| arg.to_str())
        .collect::<Option<_>>()
        .ok_or(None)?;
    let operation = match args.as_slice() {
        [] => return Ok(Command::Run),
        ["healthcheck"] => return Ok(Command::Healthcheck),
        ["pair", kind, base] => Operation::Pair {
            kind: kind.parse().map_err(|_| None)?,
            origin: pairing_origin(base).ok_or(Some(
                "the base URL must be http(s)://host[:port] with nothing after the authority; \
                 plain http only for localhost or a loopback, private, or link-local address",
            ))?,
        },
        ["devices"] => Operation::Devices,
        ["revoke", id] => Operation::Revoke(parse_id(id).ok_or(None)?),
        ["grant", id, scopes] => Operation::Grant {
            node: parse_id(id).ok_or(None)?,
            scopes: parse_scopes(scopes).ok_or(Some(
                "scopes must be `none` or a comma-separated set of shell, files, and screen",
            ))?,
        },
        ["import", "codex"] => Operation::Import("codex"),
        ["import", "claude"] => Operation::Import("claude"),
        _ => return Err(None),
    };
    Ok(Command::Operate(operation))
}

/// A positive decimal ID without sign or other characters.
fn parse_id(id: &str) -> Option<i64> {
    Some(id)
        .filter(|id| id.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|id| id.parse().ok())
        .filter(|id| *id > 0)
}

/// `none`, or a comma-separated set of distinct scope names.
fn parse_scopes(text: &str) -> Option<u32> {
    if text == "none" {
        return Some(0);
    }
    text.split(',').try_fold(0, |scopes, name| {
        let scope = match name {
            "shell" => node_wire::SHELL,
            "files" => node_wire::FILES,
            "screen" => node_wire::SCREEN,
            _ => return None,
        };
        ((scopes & scope) == 0).then_some(scopes | scope)
    })
}

/// The origin pairing links are built on, or `None` when `base` is not a
/// bare origin or would send the device key over plain HTTP to a host that
/// is not local.
fn pairing_origin(base: &str) -> Option<String> {
    let url = Url::parse(base).ok()?;
    let bare = url.username().is_empty()
        && url.password().is_none()
        && url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none();
    let trusted = match url.scheme() {
        "https" => true,
        "http" => match url.host()? {
            Host::Domain(domain) => domain == "localhost",
            Host::Ipv4(ip) => local(IpAddr::V4(ip)),
            Host::Ipv6(ip) => local(IpAddr::V6(ip)),
        },
        _ => false,
    };
    (bare && trusted).then(|| url.origin().ascii_serialization())
}

/// Loopback, private IPv4, link-local, or IPv6 unique-local.
fn local(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => v6.is_loopback() || v6.is_unique_local() || v6.is_unicast_link_local(),
    }
}

/// Runs an operator command on a migrated database. Errors are reported as
/// codes only.
async fn operate(operation: Operation) -> ExitCode {
    let config = match Config::from_env() {
        Ok(config) => config,
        Err(err) => {
            eprintln!("croffle-engine: invalid configuration: {err}");
            return ExitCode::FAILURE;
        }
    };
    let pool = match db::connect(config.database().clone()).await {
        Ok(pool) => pool,
        Err(failure) => {
            eprintln!("croffle-engine: database connection failed: {failure}");
            return ExitCode::FAILURE;
        }
    };
    let result = match db::migrate(&pool).await {
        Ok(()) => execute(&pool, operation).await,
        Err(failure) => {
            eprintln!("croffle-engine: database migration failed: {failure}");
            Err(None)
        }
    };
    pool.close().await;
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(fault) => {
            if let Some(fault) = fault {
                eprintln!("croffle-engine: failed: {}", fault.code());
            }
            ExitCode::FAILURE
        }
    }
}

async fn execute(pool: &PgPool, operation: Operation) -> Result<(), Option<Fault>> {
    let auth = Auth::new(pool.clone());
    match operation {
        Operation::Pair { kind, origin } => {
            let token = auth.issue(kind).await?;
            println!("{origin}/#pair={token}");
        }
        Operation::Devices => {
            for device in auth.devices().await? {
                let state = if device.revoked { "revoked" } else { "active" };
                println!("{} {} {state}", device.id, device.kind.as_str());
            }
        }
        Operation::Revoke(id) => {
            auth.revoke(id).await?;
        }
        Operation::Grant { node, scopes } => nodes::grant(pool, node, scopes).await?,
        Operation::Import(provider) => {
            let limit = u64::try_from(ai::MAX_CREDENTIAL + 1).unwrap_or(u64::MAX);
            let mut bytes = Zeroizing::new(Vec::new());
            if tokio::io::stdin()
                .take(limit)
                .read_to_end(&mut bytes)
                .await
                .is_err()
            {
                eprintln!("croffle-engine: cannot read the credential from stdin");
                return Err(None);
            }
            ai::import(pool, provider, &bytes).await?;
        }
    }
    Ok(())
}

async fn run() -> ExitCode {
    let level = match logging::level_from_env() {
        Ok(level) => level,
        Err(err) => {
            // Logging is not set up yet, so this goes to stderr directly.
            eprintln!("croffle-engine: invalid configuration: {err}");
            return ExitCode::FAILURE;
        }
    };
    logging::init(level);

    let config = match Config::from_env() {
        Ok(config) => config,
        Err(err) => {
            tracing::error!(config.variable = err.variable(), error = %err, "invalid configuration");
            return ExitCode::FAILURE;
        }
    };
    // Read once, before serving; the error names neither path nor content.
    let web = match config.web_root().load() {
        Ok(web) => web,
        Err(err) => {
            tracing::error!(error = %err, "cannot load the web UI");
            return ExitCode::FAILURE;
        }
    };

    let pool = match db::connect(config.database().clone()).await {
        Ok(pool) => pool,
        Err(failure) => {
            tracing::error!(
                db.kind = failure.kind(),
                db.sqlstate = failure.sqlstate(),
                "database connection failed"
            );
            return ExitCode::FAILURE;
        }
    };
    if let Err(failure) = db::migrate(&pool).await {
        tracing::error!(
            db.kind = failure.kind(),
            db.sqlstate = failure.sqlstate(),
            "database migration failed"
        );
        pool.close().await;
        return ExitCode::FAILURE;
    }
    let adapter: Arc<dyn ai::Adapter> = match ai::configured(pool.clone()) {
        Ok(adapter) => adapter,
        Err(fault) => {
            tracing::error!(ai.fault = fault.code(), "invalid AI configuration");
            pool.close().await;
            return ExitCode::FAILURE;
        }
    };
    let web_assets = web.as_ref().map(web::WebAssets::asset_count);
    let mut state = http::AppState::with_adapter(pool.clone(), adapter);
    if let Some(web) = web {
        state = state.with_web(web);
    }
    if let Err((integration, fault)) = integrate(&mut state) {
        tracing::error!(
            integration,
            integration.fault = fault.code(),
            "invalid integration configuration"
        );
        pool.close().await;
        return ExitCode::FAILURE;
    }

    let listener = match TcpListener::bind(config.bind_addr()).await {
        Ok(listener) => listener,
        Err(err) => {
            tracing::error!(addr = %config.bind_addr(), error = %err, "cannot listen");
            pool.close().await;
            return ExitCode::FAILURE;
        }
    };
    let ingress = config.ingress();
    match listener.local_addr() {
        Ok(addr) => tracing::info!(
            addr = %addr,
            ingress.allow_public = ingress.allow_public(),
            ingress.trusted_proxy = ingress.trusts_proxy(),
            web.assets = web_assets,
            "listening"
        ),
        Err(err) => tracing::warn!(error = %err, "listening on an unknown address"),
    }

    state.channels.start(state.clone());
    state.hosted.start(state.clone());
    let app = http::router(state);
    let result = server::serve(listener, app, ingress.clone(), shutdown_signal()).await;
    pool.close().await;
    match result {
        Ok(()) => {
            tracing::info!("stopped");
            ExitCode::SUCCESS
        }
        Err(err) => {
            tracing::error!(error = %err, "server failed");
            ExitCode::FAILURE
        }
    }
}

/// Configures the opt-in outbound integrations from the environment on one
/// shared HTTP client. Each stays disabled unless its variables are set; an
/// error names the integration, never a value.
fn integrate(state: &mut http::AppState) -> Result<(), (&'static str, Fault)> {
    let client = outbound::client().map_err(|fault| ("outbound", fault))?;
    state.channels = Channels::configured(client.clone()).map_err(|fault| ("channels", fault))?;
    state.hosted = Hosted::configured(client.clone()).map_err(|fault| ("hosted", fault))?;
    state.telemetry = Telemetry::configured(client).map_err(|fault| ("telemetry", fault))?;
    Ok(())
}

async fn run_healthcheck() -> ExitCode {
    let bind_addr = match config::bind_addr_from_lookup(|name| std::env::var_os(name)) {
        Ok(addr) => addr,
        Err(err) => {
            eprintln!("croffle-engine healthcheck: {err}");
            return ExitCode::FAILURE;
        }
    };
    match healthcheck::check(healthcheck::probe_addr(bind_addr)).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("croffle-engine healthcheck: {err}");
            ExitCode::FAILURE
        }
    }
}

/// Resolves on Ctrl-C or, on Unix, SIGTERM (sent by `docker stop`).
async fn shutdown_signal() {
    let ctrl_c = async {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {}
        () = terminate => {}
    }
    tracing::info!("shutdown requested");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_links_use_trusted_bare_origins() {
        // Private test addresses are built, never written as literals.
        let private = format!("http://{}:8080", std::net::Ipv4Addr::new(10, 1, 2, 3));
        let unique_local = format!(
            "http://[{}]",
            std::net::Ipv6Addr::new(0xfd00, 0, 0, 0, 0, 0, 0, 1)
        );
        for (base, origin) in [
            (private.as_str(), private.as_str()),
            (unique_local.as_str(), unique_local.as_str()),
            ("http://localhost:8080", "http://localhost:8080"),
            ("http://localhost:8080/", "http://localhost:8080"),
            ("http://127.0.0.1:8080", "http://127.0.0.1:8080"),
            ("http://[::1]:8080", "http://[::1]:8080"),
            ("https://engine.example.com", "https://engine.example.com"),
            (
                "https://engine.example.com:443/",
                "https://engine.example.com",
            ),
            (
                "HTTPS://Engine.Example.com:8443",
                "https://engine.example.com:8443",
            ),
        ] {
            assert_eq!(pairing_origin(base).as_deref(), Some(origin), "{base}");
        }
        for base in [
            "http://engine.example.com",
            "http://203.0.113.7:8080",
            "http://[2001:db8::1]",
            "http://localhost.example.com",
            "https://engine.example.com/app",
            "https://engine.example.com/?x=1",
            "https://engine.example.com/#pair=x",
            "https://user:pass@engine.example.com",
            "ws://localhost:8080",
            "localhost:8080",
            "",
        ] {
            assert_eq!(pairing_origin(base), None, "{base}");
        }
    }

    #[test]
    fn arguments_parse_strictly() {
        let parse = |args: &[&str]| {
            let args: Vec<OsString> = args.iter().map(OsString::from).collect();
            parse(&args)
        };
        assert!(matches!(parse(&[]), Ok(Command::Run)));
        assert!(matches!(parse(&["healthcheck"]), Ok(Command::Healthcheck)));
        assert!(matches!(
            parse(&["pair", "node", "http://localhost:8080"]),
            Ok(Command::Operate(Operation::Pair {
                kind: Kind::Node,
                ..
            }))
        ));
        assert!(matches!(
            parse(&["revoke", "42"]),
            Ok(Command::Operate(Operation::Revoke(42)))
        ));
        assert!(matches!(
            parse(&["import", "claude"]),
            Ok(Command::Operate(Operation::Import("claude")))
        ));
        for (scopes, expected) in [
            ("none", 0),
            ("shell", node_wire::SHELL),
            ("files,shell", node_wire::SHELL | node_wire::FILES),
            (
                "shell,files,screen",
                node_wire::SHELL | node_wire::FILES | node_wire::SCREEN,
            ),
        ] {
            assert!(
                matches!(
                    parse(&["grant", "7", scopes]),
                    Ok(Command::Operate(Operation::Grant { node: 7, scopes: granted }))
                        if granted == expected
                ),
                "{scopes}"
            );
        }
        for bad in [
            &["pair", "admin", "http://localhost:8080"][..],
            &["pair", "device"][..],
            &["pair", "device", "http://engine.example.com"][..],
            &["revoke", "0"][..],
            &["revoke", "-1"][..],
            &["revoke", "+1"][..],
            &["revoke", "x"][..],
            &["import", "other"][..],
            &["import", "codex", "secret"][..],
            &["devices", "extra"][..],
            &["grant", "7"][..],
            &["grant", "0", "shell"][..],
            &["grant", "x", "shell"][..],
            &["grant", "7", ""][..],
            &["grant", "7", "all"][..],
            &["grant", "7", "Shell"][..],
            &["grant", "7", "shell,"][..],
            &["grant", "7", "shell,,files"][..],
            &["grant", "7", "shell,shell"][..],
            &["grant", "7", "shell, files"][..],
            &["grant", "7", "none,shell"][..],
            &["grant", "7", "shell", "files"][..],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }
}
