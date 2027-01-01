//! The command line of the `croffle-engine` binary, which only calls [`main`].
//!
//! It is in the library because an optimized build compiles the `async fn`s a
//! crate awaits again in that crate: in the binary, that was the whole engine.
//!
//! - no arguments: run the engine (load the web UI from `CROFFLE_WEB_ROOT`
//!   or `web/dist` when present, locate the AI profile root, connect to
//!   PostgreSQL, apply migrations, load the secret key from
//!   `CROFFLE_SECRET_KEY` or beside the AI profile root, where the first
//!   start generates it, and bring encrypted data up to date (refusing to
//!   start when the key is invalid, missing, or not the one of that data),
//!   store the initial AI provider from
//!   `CROFFLE_AI` on a fresh database, close AI turns a previous run left
//!   open, configure the opt-in channels, notifications, and telemetry from
//!   the environment (refusing to start when one is set but invalid), start
//!   the federation, shared room, schedule, document embedding, idle MEMORY review, and skill learning
//!   workers (each bot's stored learning settings decide what the last two
//!   do), serve HTTP until SIGTERM or Ctrl-C, which stop it at once, or
//!   until SIGUSR1 (sent by the development
//!   reloader) and then nothing is left to do: meanwhile it keeps serving
//!   and answering messages and approvals, and starts no automatic turn;
//!   a SIGTERM or Ctrl-C during that drain still stops it at once);
//! - `healthcheck`: probe `/healthz` on the local engine and exit 0 only if
//!   it reports ready;
//! - operator commands, which work on the database named by `DATABASE_URL`
//!   (applying pending migrations first, except for those that only read:
//!   `delete-invitation-rooms --dry-run` and `rooms-in-log status` refuse a
//!   database with any) and never go through HTTP:
//!   - `pair <device|node> [ORIGIN]`: issue a single-use pairing token and
//!     print the pairing link `<origin>/#pair=<token>` on stdout. The first
//!     device link also sets up the owner's profile. The token
//!     sits in the URL fragment, which browsers never send to a server.
//!     Plain `http` is accepted only for `localhost` and loopback, private,
//!     or link-local IP addresses; any other host needs `https`;
//!   - `migrate-workspaces [--dry-run]`: verify and import the former member
//!     databases into the shared RLS database before starting the engine;
//!     a dry run rolls all database changes back;
//!   - `delete-invitation-rooms --dry-run`: count the shared rooms of
//!     invitation codes in every account and change nothing;
//!   - `delete-invitation-rooms --confirm <TOTAL>`: close these rooms and
//!     delete them with their history for good, only if there are exactly
//!     `TOTAL`. Needs a backup first; nothing brings them back;
//!   - `rooms-in-log status|on|off`: show or set whether friend and group
//!     chats are read from the chat log. `off` lasts until `on`, which is
//!     refused unless every copy in the log equals its original;
//!   - `devices`: list active devices and nodes as `<id> <kind> active`,
//!     without key material;
//!   - `revoke <id>`: revoke a device or node, deleting it;
//!   - `grant <id> <scopes>`: set the scopes of a paired, active node to a
//!     comma-separated set of `shell`, `files`, `screen`, `browser`, and
//!     `mcp`, or `none` to withdraw them all. A connected node is
//!     disconnected and picks up the new grant when it reconnects. Paired
//!     devices can grant in the app too; either way the node's own
//!     configured scopes still bound what it does.
//!
//! AI accounts are signed in through the vendor CLI's own login flow in the
//! app; the engine never reads, imports, or stores their credentials.
//!
//! Exit codes: 0 success, 1 failure, 2 usage error.

use std::ffi::OsString;
use std::net::IpAddr;
use std::process::ExitCode;

use crate::Fault;
use crate::auth::{Auth, Kind};
use crate::channels::Channels;
use crate::config::{self, Config, ConfigError};
use crate::db::PgPool;
use crate::documents::idle::learning;
use crate::nodes::{Hub, browser};
use crate::notifications::Notifications;
use crate::people::invitation_rooms::{self, Stopped};
use crate::telemetry::Telemetry;
use crate::{
    accounts, ai, chat, db, federation, healthcheck, http, logging, node_wire, nodes, outbound,
    people, script, secrets, server, web,
};
use tokio::net::TcpListener;
use url::{Host, Url};

const USAGE: &str = "\
usage: croffle-engine [COMMAND]
  (no command)                          run the engine
  healthcheck                           exit 0 only if the local engine is ready
  migrate-workspaces [--dry-run]        import existing member workspaces before startup
  pair <device|node> [ORIGIN]           print a one-time pairing link on the origin
                                        the app opens at (default http://localhost:8080)
  delete-invitation-rooms --dry-run     count the shared rooms of invitation codes
  delete-invitation-rooms --confirm <TOTAL>
                                        delete these rooms and their history for good,
                                        if there are exactly TOTAL; back up the
                                        database first
  rooms-in-log <status|on|off>          show or set whether friend and group chats are
                                        read from the chat log; off lasts until on
  devices                               list paired devices and nodes
  revoke <ID>                           revoke a device or node
  grant <ID> <SCOPES>                   set the scopes of a paired node: none, or a
                                        comma-separated set of shell, files, screen,
                                        browser, and mcp
delete-invitation-rooms --dry-run and rooms-in-log status change nothing. After
an update they need the new engine to have started once.
Operator commands use the database in DATABASE_URL. With Docker Compose, run
them in the engine container, where it is set:
  docker compose exec engine croffle-engine pair device";

/// Target of these log events: the crate, as for a binary.
const LOG: &str = env!("CARGO_CRATE_NAME");
/// Origin of pairing links when `pair` gets none: where the app opens with
/// the default Docker Compose setup.
const DEFAULT_ORIGIN: &str = "http://localhost:8080";
/// Hint for a missing or invalid ID.
const ID_HINT: &str = "IDs are positive whole numbers; list them with `croffle-engine devices`";
/// Hint for a missing or invalid pairing kind.
const KIND_HINT: &str = "pair needs a kind: `device` for a browser or the app, \
                         `node` for a computer running croffle-node";

/// Hint for `delete-invitation-rooms` without a valid choice.
const ROOMS_HINT: &str = "delete-invitation-rooms deletes for good and needs one of two choices: \
                          `--dry-run` to count the rooms, or, after a backup of the database, \
                          `--confirm <TOTAL>` with exactly the total it showed";

/// Hint for `rooms-in-log` without a valid choice.
const LOG_HINT: &str = "rooms-in-log needs one of `status`, `on` or `off`";

/// An operator command run against the database.
enum Operation {
    /// Without a choice only show.
    RoomsInLog(Option<bool>),
    /// Without a confirmed total only count.
    DeleteInvitationRooms(Option<i64>),
    Pair {
        kind: Kind,
        origin: String,
    },
    Devices,
    Revoke(i64),
    Grant {
        node: i64,
        scopes: u32,
    },
}

impl Operation {
    /// Those that promise to change nothing leave even pending migrations.
    fn only_reads(&self) -> bool {
        matches!(
            self,
            Self::RoomsInLog(None) | Self::DeleteInvitationRooms(None)
        )
    }
}

enum Command {
    Run,
    Healthcheck,
    MigrateWorkspaces { dry_run: bool },
    Operate(Operation),
}

/// Runs the `croffle-engine` binary.
pub fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    if matches!(args.as_slice(), [arg] if arg == croffle_provider::WORKER) {
        return croffle_provider::run_worker(false);
    }
    if matches!(args.as_slice(), [arg] if arg == script::WORKER) {
        return script::run_worker();
    }
    start(&args)
}

#[tokio::main]
async fn start(args: &[OsString]) -> ExitCode {
    match parse(args) {
        Ok(Command::Run) => run().await,
        Ok(Command::Healthcheck) => run_healthcheck().await,
        Ok(Command::MigrateWorkspaces { dry_run }) => migrate_workspaces(dry_run).await,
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
        ["migrate-workspaces"] => return Ok(Command::MigrateWorkspaces { dry_run: false }),
        ["migrate-workspaces", "--dry-run"] => {
            return Ok(Command::MigrateWorkspaces { dry_run: true });
        }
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
        ["delete-invitation-rooms", "--dry-run"] => Operation::DeleteInvitationRooms(None),
        ["delete-invitation-rooms", "--confirm", total] => {
            Operation::DeleteInvitationRooms(Some(parse_total(total).ok_or(Some(ROOMS_HINT))?))
        }
        ["delete-invitation-rooms", ..] => return Err(Some(ROOMS_HINT)),
        ["rooms-in-log", "status"] => Operation::RoomsInLog(None),
        ["rooms-in-log", "on"] => Operation::RoomsInLog(Some(true)),
        ["rooms-in-log", "off"] => Operation::RoomsInLog(Some(false)),
        ["rooms-in-log", ..] => return Err(Some(LOG_HINT)),
        ["devices"] => Operation::Devices,
        ["revoke", id] => Operation::Revoke(parse_id(id).ok_or(Some(ID_HINT))?),
        ["revoke"] => return Err(Some(ID_HINT)),
        ["grant", id, scopes] => Operation::Grant {
            node: parse_id(id).ok_or(Some(ID_HINT))?,
            scopes: parse_scopes(scopes).ok_or(Some(
                "scopes must be `none` or a comma-separated set of shell, files, screen, \
                 browser, mcp",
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
    parse_total(id).filter(|id| *id > 0)
}

/// A decimal number without sign or other characters.
fn parse_total(total: &str) -> Option<i64> {
    Some(total)
        .filter(|total| total.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|total| total.parse().ok())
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
            "mcp" => node_wire::MCP,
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

/// The importer owns its migration transaction, including rolling back schema
/// changes in dry-run mode. Never run the ordinary startup migrator first.
async fn migrate_workspaces(dry_run: bool) -> ExitCode {
    logging::init(logging::DEFAULT_LEVEL);
    let options = match std::env::var(config::DATABASE_URL) {
        Ok(url) => match url.parse::<sqlx::postgres::PgConnectOptions>() {
            Ok(options) => options,
            Err(_) => {
                eprintln!("croffle-engine: DATABASE_URL is invalid");
                return ExitCode::FAILURE;
            }
        },
        Err(_) => {
            eprintln!("croffle-engine: DATABASE_URL is required but not set");
            eprintln!("  next: set DATABASE_URL to the original database's migration owner URL");
            return ExitCode::FAILURE;
        }
    };
    match db::importer::run(options, dry_run).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            eprintln!("croffle-engine: workspace migration failed: {failure}");
            eprintln!(
                "  next: keep the engine stopped, restore access to the original and member \
                 databases, then retry migrate-workspaces --dry-run"
            );
            ExitCode::FAILURE
        }
    }
}

fn runtime_hint(failure: &db::DbFailure) -> &'static str {
    if failure.kind() == "workspace_import_required" {
        "stop the engine and run croffle-engine migrate-workspaces --dry-run, then \
         croffle-engine migrate-workspaces before starting it again"
    } else {
        "provision the restricted LOGIN role croffle_runtime with the database password \
         (or set CROFFLE_RUNTIME_PASSWORD), remove owner/privileged memberships, and retry"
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
    if accounts::check_primary(&pool).await.is_err() {
        eprintln!("croffle-engine: DATABASE_URL must name the installation's original database");
        pool.close().await;
        return ExitCode::FAILURE;
    }
    if operation.only_reads() {
        let problem = match db::is_current(&pool).await {
            Ok(true) => None,
            Ok(false) => Some((
                "the database is not on the version of this engine; nothing was changed".to_owned(),
                "start the updated engine once, which updates the database, then retry",
            )),
            Err(failure) => Some((
                format!("cannot read the version of the database: {failure}"),
                "DATABASE_URL must use the engine's own database role; retry with it",
            )),
        };
        if let Some((problem, next)) = problem {
            eprintln!("croffle-engine: {problem}");
            eprintln!("  next: {next}");
            pool.close().await;
            return ExitCode::FAILURE;
        }
    } else if let Err(failure) = db::migrate(&pool).await {
        eprintln!("croffle-engine: database migration failed: {failure}");
        eprintln!(
            "  next: DATABASE_URL must use the engine's own database role, which owns the \
             croffle schema; retry with it"
        );
        pool.close().await;
        return ExitCode::FAILURE;
    }
    let runtime = db::runtime(&pool).await;
    pool.close().await;
    let pool = match runtime {
        Ok(pool) => pool,
        Err(failure) => {
            eprintln!("croffle-engine: runtime database setup failed: {failure}");
            eprintln!("  next: {}", runtime_hint(&failure));
            return ExitCode::FAILURE;
        }
    };
    let result = execute(&pool, &operation).await;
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
        (Operation::Pair { .. }, Fault::Conflict) => Some(
            "owner setup ended while issuing the link; check `croffle-engine devices` before \
             pairing another device",
        ),
        (Operation::Pair { .. }, Fault::Limited) => Some(
            "too many unused pairing links are waiting; use one, or wait up to 5 minutes for \
             them to expire",
        ),
        (Operation::DeleteInvitationRooms(_), Fault::Conflict) => Some(
            "a bot is still answering in one of these rooms; wait until it has ended, count \
             again with --dry-run, then retry",
        ),
        (Operation::DeleteInvitationRooms(_), Fault::Invalid) => Some(
            "the engine's secret key could not be used; run the command in the engine \
             container, with the same key and AI home as the engine, then retry",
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
            let token = match kind {
                Kind::Device => {
                    let (token, action) = match auth.issue_owner_setup().await? {
                        Some(token) => (
                            token,
                            "choose the owner's username and display name and pair this device. \
                             This replaces any previous owner setup link.",
                        ),
                        None => (auth.issue(*kind).await?, "pair it."),
                    };
                    eprintln!(
                        "Open this link once, within 5 minutes, in the browser or app to {action} \
                         It works only if the app opens at {origin}; otherwise run \
                         `croffle-engine pair device <ORIGIN>` with that address."
                    );
                    token
                }
                Kind::Node => {
                    let token = auth.issue(*kind).await?;
                    eprintln!(
                        "On the node computer, run `croffle pair` and paste this link when \
                         asked, within 5 minutes; it works once."
                    );
                    token
                }
            };
            // Only the link goes to stdout, so scripts can capture it.
            println!("{origin}/#pair={token}");
        }
        Operation::DeleteInvitationRooms(None) => count_rooms(pool).await?,
        Operation::DeleteInvitationRooms(Some(total)) => {
            delete_rooms(pool, *total)
                .await
                .map_err(|stopped| match stopped {
                    Stopped::Failed(fault) => Some(fault),
                    Stopped::Total(found) => {
                        eprintln!(
                            "croffle-engine: stopped: there are {found} such rooms now, not {total}"
                        );
                        eprintln!("  next: count again with --dry-run and confirm that total");
                        None
                    }
                })?;
        }
        Operation::RoomsInLog(None) => show_rooms(&people::log::survey(pool).await?),
        Operation::RoomsInLog(Some(false)) => {
            people::log::set_in_log(pool, false).await?;
            println!("in log: off (set by the operator)");
        }
        Operation::RoomsInLog(Some(true)) => {
            let survey = people::log::survey(pool).await?;
            if survey.verified != survey.rooms {
                show_rooms(&survey);
                eprintln!("croffle-engine: refused: not every room in the log equals its original");
                eprintln!(
                    "  next: keep the engine running, which copies what is missing and replaces \
                     what differs when it starts and once a day, then retry"
                );
                return Err(None);
            }
            people::log::set_in_log(pool, true).await?;
            println!("in log: on (set by the operator)");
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

/// Counts and room IDs, never a name or a text.
fn show_rooms(survey: &people::log::Survey) {
    println!(
        "in log: {} (set by the {})",
        if survey.in_log { "on" } else { "off" },
        if survey.by_operator {
            "operator"
        } else {
            "engine"
        },
    );
    println!(
        "rooms {}: copied {}, verified {}, differing {}",
        survey.rooms,
        survey.copied,
        survey.verified,
        survey.differing.len(),
    );
    for room in &survey.differing {
        println!("differing {room}");
    }
}

/// The counts go to stdout, one line per account and the total last.
async fn count_rooms(pool: &PgPool) -> Result<(), Fault> {
    let accounts = invitation_rooms::survey(pool).await?;
    for account in &accounts {
        let rooms = &account.rooms;
        println!(
            "account {}: started here {} open, {} closed; joined {} open, {} closed; \
             with posts {}; latest {}",
            account.id,
            rooms.started_open,
            rooms.started_closed,
            rooms.joined_open,
            rooms.joined_closed,
            rooms.with_posts,
            rooms.latest.as_deref().unwrap_or("none"),
        );
    }
    let total = invitation_rooms::total(&accounts);
    println!("total {total}");
    eprintln!("Nothing was changed.");
    if total > 0 {
        eprintln!(
            "Deleting cannot be undone. Back up the database and check that the backup can be \
             restored. Then, while the engine is running, run\n  \
             croffle-engine delete-invitation-rooms --confirm {total}"
        );
    }
    Ok(())
}

async fn delete_rooms(pool: &PgPool, total: i64) -> Result<(), Stopped> {
    eprintln!(
        "Closing the open rooms and telling other servers. This can take a few minutes; nothing \
         is deleted yet."
    );
    let untold = invitation_rooms::close(pool, total, invitation_rooms::GUEST_WAIT).await?;
    if !untold.is_empty() {
        println!("These servers did not confirm that a room is closed; it may look open there:");
        for peer in untold {
            println!("  {peer}");
        }
    }
    let erased = match invitation_rooms::erase(pool, total).await {
        Ok(erased) => erased,
        Err(stopped) => {
            eprintln!(
                "Stopped while deleting. Accounts that were done stay done, the others still \
                 have all their rooms, now closed. Count again with --dry-run before retrying."
            );
            return Err(stopped);
        }
    };
    println!("Deleted {} rooms with their history.", erased.rooms);
    println!(
        "Not deleted, because this command cannot:\n  \
         - the events of {} hidden chats in which bots answered these rooms: the chats are \
         marked deleted, but the log keeps what was said in them\n  \
         - notes that a bot made from these rooms\n  \
         - sessions at the AI providers\n  \
         - backups\n  \
         - the copies of the other people in these rooms",
        erased.hidden_chats
    );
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
                target: LOG,
                { config.variable = err.variable(), error = %err, next = config_hint(&err) },
                "invalid configuration"
            );
            return ExitCode::FAILURE;
        }
    };
    // Read once, before serving; the error names neither path nor content.
    let web = match web::load(config.web_root()) {
        Ok(web) => web,
        Err(err) => {
            tracing::error!(target: LOG, error = %err, "cannot load the web UI");
            return ExitCode::FAILURE;
        }
    };
    // Only the profile root is located; nothing is created and no CLI is
    // needed until an account is used.
    let ai = match ai::Ai::from_env() {
        Ok(ai) => ai,
        Err(fault) => {
            tracing::error!(target: LOG, { ai.fault = fault.code() }, "invalid AI configuration");
            return ExitCode::FAILURE;
        }
    };

    let pool = match db::connect(config.database().clone()).await {
        Ok(pool) => pool,
        Err(failure) => {
            tracing::error!(
                target: LOG,
                { db.kind = failure.kind(), db.sqlstate = failure.sqlstate() },
                "database connection failed"
            );
            return ExitCode::FAILURE;
        }
    };
    if let Err(fault) = accounts::check_primary(&pool).await {
        tracing::error!(
            target: LOG,
            { db.fault = fault.code() },
            "DATABASE_URL must name the installation's original database"
        );
        pool.close().await;
        return ExitCode::FAILURE;
    }
    if let Err(failure) = db::migrate(&pool).await {
        tracing::error!(
            target: LOG,
            { db.kind = failure.kind(), db.sqlstate = failure.sqlstate() },
            "database migration failed"
        );
        pool.close().await;
        return ExitCode::FAILURE;
    }
    let runtime = db::runtime(&pool).await;
    // No administrator connection remains available to serving code or workers.
    pool.close().await;
    let pool = match runtime {
        Ok(pool) => pool,
        Err(failure) => {
            tracing::error!(
                target: LOG,
                {
                    db.kind = failure.kind(),
                    db.sqlstate = failure.sqlstate(),
                    next = runtime_hint(&failure),
                },
                "runtime database setup failed"
            );
            return ExitCode::FAILURE;
        }
    };
    // The cause and the next step are logged where they are known.
    if let Err(fault) = secrets::initialize(&pool).await {
        tracing::error!(
            target: LOG,
            { secrets.fault = fault.code() },
            "cannot set up the secret key"
        );
        pool.close().await;
        return ExitCode::FAILURE;
    }
    if let Err(fault) = prepare(&pool, config.ai()).await {
        tracing::error!(target: LOG, { ai.fault = fault.code() }, "cannot prepare the AI state");
        pool.close().await;
        return ExitCode::FAILURE;
    }
    if let Err(fault) = learning::initialize(&pool).await {
        tracing::error!(
            target: LOG,
            { skill.fault = fault.code() },
            "cannot prepare skill learning"
        );
        pool.close().await;
        return ExitCode::FAILURE;
    }
    let web_assets = web.as_ref().map(web::WebAssets::asset_count);
    let nodes = Hub::with_browser_socket(browser::SOCKET.into());
    let mut state = http::AppState::with_nodes(pool.clone(), ai, nodes);
    state.stream_answers = crate::people::stream_from_env();
    if let Some(web) = web {
        state = state.with_web(web);
    }
    if let Err((integration, fault)) = integrate(&mut state, &pool).await {
        tracing::error!(
            target: LOG,
            { integration, integration.fault = fault.code() },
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
            tracing::error!(target: LOG, error = %err, "cannot handle stop signals");
            pool.close().await;
            return ExitCode::FAILURE;
        }
    };
    let listener = match TcpListener::bind(config.bind_addr()).await {
        Ok(listener) => listener,
        Err(err) => {
            tracing::error!(target: LOG, addr = %config.bind_addr(), error = %err, "cannot listen");
            pool.close().await;
            return ExitCode::FAILURE;
        }
    };
    if let Err(fault) = state.start_accounts(config.ai()).await {
        tracing::error!(
            target: LOG,
            { accounts.fault = fault.code() },
            "cannot start account workspaces; check database access and installation bindings"
        );
        pool.close().await;
        return ExitCode::FAILURE;
    }
    let ingress = config.ingress();
    match listener.local_addr() {
        Ok(addr) => tracing::info!(
            target: LOG,
            {
                addr = %addr,
                ingress.allow_public = ingress.allow_public(),
                ingress.trusted_proxy = ingress.trusts_proxy(),
                web.assets = web_assets,
            },
            "listening"
        ),
        Err(err) => tracing::warn!(target: LOG, error = %err, "listening on an unknown address"),
    }

    // The installation's outbox outlives suspension of any one account.
    let app = http::router(state.clone());
    let result = tokio::select! {
        result = server::serve(listener, app, ingress.clone(), shutdown) => result,
        never = federation::worker(&state) => match never {},
        never = people::log::worker(&state) => match never {},
    };
    drop(state);
    pool.close().await;
    match result {
        Ok(()) => {
            tracing::info!(target: LOG, "stopped");
            ExitCode::SUCCESS
        }
        Err(err) => {
            tracing::error!(target: LOG, error = %err, "server failed");
            ExitCode::FAILURE
        }
    }
}

/// Stores `initial` (empty for none) as the default AI provider unless the
/// database already has a default, then closes the AI turns a previous run
/// left open.
async fn prepare(pool: &PgPool, initial: &str) -> Result<(), Fault> {
    ai::data::seed(pool, initial).await?;
    chat::recover(pool).await
}

/// Configures the opt-in outbound integrations. Web Push needs only the
/// engine key and a paired browser's subscription. An error names the
/// integration, never a value.
async fn integrate(state: &mut http::AppState, pool: &PgPool) -> Result<(), (&'static str, Fault)> {
    let client = outbound::client().map_err(|fault| ("outbound", fault))?;
    state.channels = Channels::configured(pool, client.clone())
        .await
        .map_err(|fault| ("channels", fault))?;
    state.notifications =
        Notifications::configured(client.clone()).map_err(|fault| ("notifications", fault))?;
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
                tracing::info!(
                    target: LOG,
                    { drain.active = drain.active() },
                    "reload requested; draining"
                );
                tokio::select! {
                    () = &mut stop => {}
                    () = drain.finish() => tracing::info!(target: LOG, "drained"),
                }
            }
        }
        tracing::info!(target: LOG, "shutdown requested");
    })
}

/// Installs the Ctrl-C handler now and returns a future that resolves on
/// Ctrl-C.
#[cfg(not(unix))]
fn shutdown_signal(_drain: chat::Drain) -> std::io::Result<impl Future<Output = ()>> {
    let mut ctrl_c = tokio::signal::windows::ctrl_c()?;
    Ok(async move {
        ctrl_c.recv().await;
        tracing::info!(target: LOG, "shutdown requested");
    })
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
            parse(&["migrate-workspaces"]),
            Ok(Command::MigrateWorkspaces { dry_run: false })
        ));
        assert!(matches!(
            parse(&["migrate-workspaces", "--dry-run"]),
            Ok(Command::MigrateWorkspaces { dry_run: true })
        ));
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
            (&["rooms-in-log"][..], LOG_HINT),
            (&["rooms-in-log", "auto"][..], LOG_HINT),
            (&["delete-invitation-rooms"][..], ROOMS_HINT),
            (&["delete-invitation-rooms", "--confirm"][..], ROOMS_HINT),
            (
                &["delete-invitation-rooms", "--confirm", "-1"][..],
                ROOMS_HINT,
            ),
            (
                &["delete-invitation-rooms", "--confirm", "2", "--dry-run"][..],
                ROOMS_HINT,
            ),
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
            ("mcp", node_wire::MCP),
            ("shell,files,screen,browser,mcp", node_wire::ALL),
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
            &["migrate-workspaces", "--unknown"][..],
            &["migrate-workspaces", "--dry-run", "extra"][..],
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
