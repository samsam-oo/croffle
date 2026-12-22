//! `croffle-engine` binary.
//!
//! - no arguments: run the engine (load the web UI from `CROFFLE_WEB_ROOT`
//!   or `web/dist` when present, locate the AI profile root, connect to
//!   PostgreSQL, apply migrations, load the secret key from
//!   `CROFFLE_SECRET_KEY` or beside the AI profile root, where the first
//!   start generates it, and bring encrypted data up to date (refusing to
//!   start when the key is invalid, missing, or not the one of that data),
//!   store the initial AI provider from
//!   `CROFFLE_AI` on a fresh database, close AI turns a previous run left
//!   open, configure the opt-in channels, hosted push, and telemetry from
//!   the environment (refusing to start when one is set but invalid), start
//!   the schedule, document embedding and idle MEMORY review workers (the review is
//!   off with `CROFFLE_IDLE_REVIEW=0`) and, only with `CROFFLE_SKILL_REVIEW=1`,
//!   the skill learning worker, serve HTTP until SIGTERM or Ctrl-C,
//!   which stop it at once, or until SIGUSR1 (sent by the development
//!   reloader) and then nothing is left to do: meanwhile it keeps serving
//!   and answering messages and approvals, and starts no automatic turn;
//!   a SIGTERM or Ctrl-C during that drain still stops it at once);
//! - `healthcheck`: probe `/healthz` on the local engine and exit 0 only if
//!   it reports ready;
//! - operator commands, which work on the database named by `DATABASE_URL`
//!   (applying pending migrations first) and never go through HTTP:
//!   - `pair <device|node> <base-url>`: issue a single-use pairing token and
//!     print the pairing link `<origin>/#pair=<token>` on stdout. The token
//!     sits in the URL fragment, which browsers never send to a server.
//!     Plain `http` is accepted only for `localhost` and loopback, private,
//!     or link-local IP addresses; any other host needs `https`;
//!   - `devices`: list active devices and nodes as `<id> <kind> active`,
//!     without key material;
//!   - `revoke <id>`: revoke a device or node, deleting it;
//!   - `grant <id> <scopes>`: set the scopes of a paired, active node to a
//!     comma-separated set of `shell`, `files`, `screen`, and `browser`, or
//!     `none` to withdraw them all. A connected node is disconnected and
//!     picks up the new grant when it reconnects. Paired devices can grant in
//!     the app too; either way the node's own configured scopes still bound
//!     what it does.
//!
//! AI accounts are signed in through the vendor CLI's own login flow in the
//! app; the engine never reads, imports, or stores their credentials.
//!
//! Exit codes: 0 success, 1 failure, 2 usage error.

use std::ffi::OsString;
use std::net::IpAddr;
use std::process::ExitCode;

use croffle_engine::Fault;
use croffle_engine::auth::{Auth, Kind};
use croffle_engine::channels::Channels;
use croffle_engine::config::{self, Config, ConfigError};
use croffle_engine::documents::idle::learning;
use croffle_engine::hosted::Hosted;
use croffle_engine::telemetry::Telemetry;
use croffle_engine::{
    ai, chat, db, documents, healthcheck, http, logging, node_wire, nodes, outbound, secrets,
    server, web,
};
use sqlx::PgPool;
use tokio::net::TcpListener;
use url::{Host, Url};

const USAGE: &str = "\
usage: croffle-engine [COMMAND]
  (no command)                          run the engine
  healthcheck                           exit 0 only if the local engine is ready
  pair <device|node> [ORIGIN]           print a one-time pairing link on the origin
                                        the app opens at (default http://localhost:8080)
  devices                               list paired devices and nodes
  revoke <ID>                           revoke a device or node
  grant <ID> <SCOPES>                   set the scopes of a paired node: none, or a
                                        comma-separated set of shell, files, screen,
                                        and browser
Operator commands use the database in DATABASE_URL. With Docker Compose, run
them in the engine container, where it is set:
  docker compose exec engine croffle-engine pair device";

/// Operator switch of the idle MEMORY review, which makes extra model calls
/// on the bots' accounts: `0` turns it off.
const IDLE_REVIEW: &str = "CROFFLE_IDLE_REVIEW";
/// Operator switch of skill learning, which makes extra model calls on the
/// bots' accounts: `1` turns it on.
const SKILL_REVIEW: &str = "CROFFLE_SKILL_REVIEW";
/// Successful tool steps in a chat after which skill learning reviews it.
const SKILL_REVIEW_STEPS: &str = "CROFFLE_SKILL_REVIEW_STEPS";
/// Origin of pairing links when `pair` gets none: where the app opens with
/// the default Docker Compose setup.
const DEFAULT_ORIGIN: &str = "http://localhost:8080";
/// Hint for a missing or invalid ID.
const ID_HINT: &str = "IDs are positive whole numbers; list them with `croffle-engine devices`";
/// Hint for a missing or invalid pairing kind.
const KIND_HINT: &str = "pair needs a kind: `device` for a browser or the app, \
                         `node` for a computer running croffle-node";

/// An operator command run against the database.
enum Operation {
    Pair { kind: Kind, origin: String },
    Devices,
    Revoke(i64),
    Grant { node: i64, scopes: u32 },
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
        ["pair", kind] => Operation::Pair {
            kind: kind.parse().map_err(|_| Some(KIND_HINT))?,
            origin: DEFAULT_ORIGIN.to_owned(),
        },
        ["pair", kind, base] => Operation::Pair {
            kind: kind.parse().map_err(|_| Some(KIND_HINT))?,
            origin: pairing_origin(base).ok_or(Some(
                "the origin must be the address the app opens at, http(s)://host[:port] with \
                 nothing after it, for example http://localhost:8080 or \
                 https://<ENGINE_HOST>; plain http only for localhost or a loopback, \
                 private, or link-local address",
            ))?,
        },
        ["pair"] => return Err(Some(KIND_HINT)),
        ["devices"] => Operation::Devices,
        ["revoke", id] => Operation::Revoke(parse_id(id).ok_or(Some(ID_HINT))?),
        ["revoke"] => return Err(Some(ID_HINT)),
        ["grant", id, scopes] => Operation::Grant {
            node: parse_id(id).ok_or(Some(ID_HINT))?,
            scopes: parse_scopes(scopes).ok_or(Some(
                "scopes must be `none` or a comma-separated set of shell, files, screen, browser",
            ))?,
        },
        ["import", ..] => {
            return Err(Some(
                "`import` was removed: AI accounts sign in from the app (Settings, AI) \
                 through the vendor CLI's own login",
            ));
        }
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
            "browser" => node_wire::BROWSER,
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

/// What to do about an invalid configuration; names no value.
fn config_hint(err: &ConfigError) -> &'static str {
    match err {
        ConfigError::Missing {
            name: config::DATABASE_URL,
        } => {
            "set DATABASE_URL to the postgres:// URL of the engine's database; with Docker \
             Compose, run the command in the engine container, where it is set: docker compose \
             exec engine croffle-engine <command>"
        }
        _ => "fix the variable named above, or unset it to use its default, then retry",
    }
}

/// Runs an operator command on a migrated database. Errors are reported as
/// codes with the next step to take, never with values.
async fn operate(operation: Operation) -> ExitCode {
    let config = match Config::from_env() {
        Ok(config) => config,
        Err(err) => {
            eprintln!("croffle-engine: invalid configuration: {err}");
            eprintln!("  next: {}", config_hint(&err));
            return ExitCode::FAILURE;
        }
    };
    let pool = match db::connect(config.database().clone()).await {
        Ok(pool) => pool,
        Err(failure) => {
            eprintln!("croffle-engine: database connection failed: {failure}");
            eprintln!(
                "  next: check that PostgreSQL is running and that DATABASE_URL names the \
                 engine's database (with Docker Compose: docker compose ps), then retry"
            );
            return ExitCode::FAILURE;
        }
    };
    let result = match db::migrate(&pool).await {
        Ok(()) => execute(&pool, &operation).await,
        Err(failure) => {
            eprintln!("croffle-engine: database migration failed: {failure}");
            eprintln!(
                "  next: DATABASE_URL must use the engine's own database role, which owns the \
                 croffle schema; retry with it"
            );
            Err(None)
        }
    };
    pool.close().await;
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(fault) => {
            if let Some(fault) = fault {
                eprintln!("croffle-engine: failed: {}", fault.code());
                if let Some(hint) = failure_hint(&operation, fault) {
                    eprintln!("  next: {hint}");
                }
            }
            ExitCode::FAILURE
        }
    }
}

/// What to do after `operation` failed with `fault`.
fn failure_hint(operation: &Operation, fault: Fault) -> Option<&'static str> {
    match (operation, fault) {
        (_, Fault::Unavailable) => {
            Some("the database did not answer in time; check that it is running, then retry")
        }
        (Operation::Pair { .. }, Fault::Limited) => Some(
            "too many unused pairing links are waiting; use one, or wait up to 5 minutes for \
             them to expire",
        ),
        (Operation::Revoke(_), Fault::Invalid) => {
            Some("no device or node has that ID; list them with `croffle-engine devices`")
        }
        (Operation::Grant { .. }, Fault::Invalid) => Some(
            "that ID is not an active paired node; list them with `croffle-engine devices`, \
             or pair one with `croffle-engine pair node`",
        ),
        _ => None,
    }
}

async fn execute(pool: &PgPool, operation: &Operation) -> Result<(), Option<Fault>> {
    let auth = Auth::new(pool.clone());
    match operation {
        Operation::Pair { kind, origin } => {
            let token = auth.issue(*kind).await?;
            // Only the link goes to stdout, so scripts can capture it.
            println!("{origin}/#pair={token}");
            match kind {
                Kind::Device => eprintln!(
                    "Open this link once, within 5 minutes, in the browser or app to pair it. \
                     It works only if the app opens at {origin}; otherwise run \
                     `croffle-engine pair device <ORIGIN>` with that address."
                ),
                Kind::Node => eprintln!(
                    "On the node computer, run `croffle-node pair` and paste this link when \
                     asked, within 5 minutes; it works once."
                ),
            }
        }
        Operation::Devices => {
            let devices = auth.devices().await?;
            if devices.is_empty() {
                eprintln!(
                    "No active devices or nodes; pair one with `croffle-engine pair device`."
                );
            }
            for device in devices {
                println!("{} {} active", device.id, device.kind.as_str());
            }
        }
        Operation::Revoke(id) => {
            auth.revoke(*id).await?;
        }
        Operation::Grant { node, scopes } => nodes::grant(pool, *node, *scopes).await?,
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
            tracing::error!(
                config.variable = err.variable(),
                error = %err,
                next = config_hint(&err),
                "invalid configuration"
            );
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
    let Some(review) = idle_review(std::env::var_os(IDLE_REVIEW).as_deref()) else {
        tracing::error!(
            config.variable = IDLE_REVIEW,
            next = "set it to 0 to turn off the idle MEMORY review, or 1 (the default)",
            "invalid configuration"
        );
        return ExitCode::FAILURE;
    };
    let skill_steps = match skill_review(
        std::env::var_os(SKILL_REVIEW).as_deref(),
        std::env::var_os(SKILL_REVIEW_STEPS).as_deref(),
    ) {
        Ok(steps) => steps,
        Err(variable) => {
            tracing::error!(
                config.variable = variable,
                next = "set CROFFLE_SKILL_REVIEW to 1 to turn on skill learning, or 0 (the \
                        default), and CROFFLE_SKILL_REVIEW_STEPS to 3 to 100 (default 10)",
                "invalid configuration"
            );
            return ExitCode::FAILURE;
        }
    };
    // Only the profile root is located; nothing is created and no CLI is
    // needed until an account is used.
    let ai = match ai::Ai::from_env() {
        Ok(ai) => ai,
        Err(fault) => {
            tracing::error!(ai.fault = fault.code(), "invalid AI configuration");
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
    // The cause and the next step are logged where they are known.
    if let Err(fault) = secrets::initialize(&pool).await {
        tracing::error!(secrets.fault = fault.code(), "cannot set up the secret key");
        pool.close().await;
        return ExitCode::FAILURE;
    }
    if let Err(fault) = prepare(&pool, config.ai()).await {
        tracing::error!(ai.fault = fault.code(), "cannot prepare the AI state");
        pool.close().await;
        return ExitCode::FAILURE;
    }
    if let Err(fault) = learning::switch(&pool, skill_steps.is_some()).await {
        tracing::error!(skill.fault = fault.code(), "cannot prepare skill learning");
        pool.close().await;
        return ExitCode::FAILURE;
    }
    let web_assets = web.as_ref().map(web::WebAssets::asset_count);
    let mut state =
        http::AppState::with_ai(pool.clone(), ai).with_approval_mode(config.approval_mode());
    if let Some(web) = web {
        state = state.with_web(web);
    }
    if let Err((integration, fault)) = integrate(&mut state, &pool).await {
        tracing::error!(
            integration,
            integration.fault = fault.code(),
            "invalid integration configuration"
        );
        pool.close().await;
        return ExitCode::FAILURE;
    }

    // Registered before `listening` is logged, so a stop request sent as
    // soon as the engine reports readiness is never lost.
    let shutdown = match shutdown_signal(state.drain().clone()) {
        Ok(shutdown) => shutdown,
        Err(err) => {
            tracing::error!(error = %err, "cannot handle stop signals");
            pool.close().await;
            return ExitCode::FAILURE;
        }
    };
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
            approval_mode = ?config.approval_mode(),
            "listening"
        ),
        Err(err) => tracing::warn!(error = %err, "listening on an unknown address"),
    }

    state.channels.start(state.clone());
    state.hosted.start(state.clone());
    // Background workers stop with the runtime.
    tokio::spawn(chat::schedule::worker(state.clone()));
    tokio::spawn(documents::index(pool.clone()));
    if review {
        tokio::spawn(documents::idle::worker(
            pool.clone(),
            state.events().clone(),
            state.ai().clone(),
        ));
    }
    if let Some(steps) = skill_steps {
        tokio::spawn(learning::worker(
            pool.clone(),
            state.events().clone(),
            state.ai().clone(),
            steps,
        ));
    }
    let app = http::router(state);
    let result = server::serve(listener, app, ingress.clone(), shutdown).await;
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

/// Whether the idle MEMORY review runs, from [`IDLE_REVIEW`]: unset or
/// empty and `1` run it, `0` turns it off, anything else is `None`.
fn idle_review(value: Option<&std::ffi::OsStr>) -> Option<bool> {
    match value.map(std::ffi::OsStr::to_str) {
        None | Some(Some("" | "1")) => Some(true),
        Some(Some("0")) => Some(false),
        Some(_) => None,
    }
}

/// The steps after which skill learning reviews a chat, from
/// [`SKILL_REVIEW_STEPS`], or `None` while [`SKILL_REVIEW`] is unset, empty,
/// or `0`. An invalid value of either, also while it is off, is an error
/// naming the variable.
fn skill_review(
    switch: Option<&std::ffi::OsStr>,
    steps: Option<&std::ffi::OsStr>,
) -> Result<Option<i64>, &'static str> {
    let on = match switch.map(std::ffi::OsStr::to_str) {
        None | Some(Some("" | "0")) => false,
        Some(Some("1")) => true,
        Some(_) => return Err(SKILL_REVIEW),
    };
    let steps = match steps.map(std::ffi::OsStr::to_str) {
        None | Some(Some("")) => learning::DEFAULT_STEPS,
        Some(steps) => steps
            .and_then(|steps| steps.parse::<i64>().ok())
            .filter(|steps| learning::STEPS.contains(steps))
            .ok_or(SKILL_REVIEW_STEPS)?,
    };
    Ok(on.then_some(steps))
}

/// Stores `initial` (empty for none) as the default AI provider unless the
/// database already has a default, then closes the AI turns a previous run
/// left open.
async fn prepare(pool: &PgPool, initial: &str) -> Result<(), Fault> {
    ai::data::seed(pool, initial).await?;
    chat::recover(pool).await
}

/// Configures the opt-in outbound integrations from the environment (and,
/// for channels, their stored room settings) on one shared HTTP client.
/// Each stays disabled unless its variables are set; an error names the
/// integration, never a value.
async fn integrate(state: &mut http::AppState, pool: &PgPool) -> Result<(), (&'static str, Fault)> {
    let client = outbound::client().map_err(|fault| ("outbound", fault))?;
    state.channels = Channels::configured(pool, client.clone())
        .await
        .map_err(|fault| ("channels", fault))?;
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

/// Installs the stop handlers now and returns a future that resolves on
/// SIGINT (Ctrl-C) or SIGTERM (sent by `docker stop`), or, after SIGUSR1
/// (a development reload), once `drain` has finished: every reply,
/// follow-up, and approved action is done, with no time limit beyond the
/// turns' own. A
/// stop signal during the drain still resolves at once. Handlers installed
/// here catch signals that arrive before the future is first polled.
#[cfg(unix)]
fn shutdown_signal(drain: chat::Drain) -> std::io::Result<impl Future<Output = ()>> {
    use tokio::signal::unix::{SignalKind, signal};
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;
    let mut reload = signal(SignalKind::user_defined1())?;
    Ok(async move {
        let mut stop = std::pin::pin!(async {
            tokio::select! {
                _ = interrupt.recv() => {}
                _ = terminate.recv() => {}
            }
        });
        tokio::select! {
            () = &mut stop => {}
            _ = reload.recv() => {
                tracing::info!(drain.active = drain.active(), "reload requested; draining");
                tokio::select! {
                    () = &mut stop => {}
                    () = drain.finish() => tracing::info!("drained"),
                }
            }
        }
        tracing::info!("shutdown requested");
    })
}

/// Installs the Ctrl-C handler now and returns a future that resolves on
/// Ctrl-C.
#[cfg(not(unix))]
fn shutdown_signal(_drain: chat::Drain) -> std::io::Result<impl Future<Output = ()>> {
    let mut ctrl_c = tokio::signal::windows::ctrl_c()?;
    Ok(async move {
        ctrl_c.recv().await;
        tracing::info!("shutdown requested");
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_review_is_on_unless_turned_off() {
        let switch = |value: &str| idle_review(Some(std::ffi::OsStr::new(value)));
        assert_eq!(idle_review(None), Some(true));
        assert_eq!(switch(""), Some(true));
        assert_eq!(switch("1"), Some(true));
        assert_eq!(switch("0"), Some(false));
        assert_eq!(switch("off"), None);
    }

    #[test]
    fn skill_review_is_off_unless_turned_on() {
        let read = |switch: &str, steps: &str| {
            skill_review(
                Some(std::ffi::OsStr::new(switch)),
                Some(std::ffi::OsStr::new(steps)),
            )
        };
        assert_eq!(skill_review(None, None), Ok(None));
        assert_eq!(read("", ""), Ok(None));
        assert_eq!(read("0", "20"), Ok(None));
        assert_eq!(read("1", ""), Ok(Some(10)));
        assert_eq!(read("1", "3"), Ok(Some(3)));
        assert_eq!(read("1", "100"), Ok(Some(100)));
        assert_eq!(read("yes", ""), Err(SKILL_REVIEW));
        for steps in ["2", "101", "-5", "ten"] {
            assert_eq!(read("1", steps), Err(SKILL_REVIEW_STEPS), "{steps}");
            assert_eq!(read("0", steps), Err(SKILL_REVIEW_STEPS), "{steps}");
        }
    }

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
            parse(&["pair", "device"]),
            Ok(Command::Operate(Operation::Pair { kind: Kind::Device, origin }))
                if origin == DEFAULT_ORIGIN
        ));
        assert!(matches!(
            parse(&["revoke", "42"]),
            Ok(Command::Operate(Operation::Revoke(42)))
        ));
        for (args, hint) in [
            (&["pair"][..], KIND_HINT),
            (&["pair", "admin"][..], KIND_HINT),
            (&["revoke"][..], ID_HINT),
            (&["revoke", "x"][..], ID_HINT),
            (&["grant", "0", "shell"][..], ID_HINT),
        ] {
            assert!(
                matches!(parse(args), Err(Some(text)) if text == hint),
                "{args:?}"
            );
        }
        for (scopes, expected) in [
            ("none", 0),
            ("shell", node_wire::SHELL),
            ("files,shell", node_wire::SHELL | node_wire::FILES),
            (
                "shell,files,screen",
                node_wire::SHELL | node_wire::FILES | node_wire::SCREEN,
            ),
            ("browser", node_wire::BROWSER),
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
            &["pair", "device", "http://engine.example.com"][..],
            &["pair", "device", "http://localhost:8080", "extra"][..],
            &["revoke", "0"][..],
            &["revoke", "-1"][..],
            &["revoke", "+1"][..],
            &["revoke", "x"][..],
            &["import", "codex"][..],
            &["import", "claude"][..],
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
