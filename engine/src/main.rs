//! `croffle-engine` binary.
//!
//! - no arguments: run the engine (connect to PostgreSQL, apply migrations,
//!   serve HTTP until SIGTERM or Ctrl-C);
//! - `healthcheck`: probe `/healthz` on the local engine and exit 0 only if
//!   it reports ready.
//!
//! Exit codes: 0 success, 1 failure, 2 usage error.

use std::process::ExitCode;

use croffle_engine::config::{self, Config};
use croffle_engine::{db, healthcheck, http, logging, server};
use tokio::net::TcpListener;

const USAGE: &str = "usage: croffle-engine [healthcheck]";

#[tokio::main]
async fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    match (args.next(), args.next()) {
        (None, _) => run().await,
        (Some(command), None) if command == "healthcheck" => run_healthcheck().await,
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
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
            "listening"
        ),
        Err(err) => tracing::warn!(error = %err, "listening on an unknown address"),
    }

    let app = http::router(http::AppState::new(pool.clone()));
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
