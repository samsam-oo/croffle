//! Installation identity and exact peer policy. A device selects its own
//! workspace for authentication, never the database that owns this policy.

use axum::extract::{Extension, Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use url::Host;

use crate::accounts::directory;
use crate::http::{self, AppState};
use crate::ingress::ClientAddr;
use crate::{Fault, api, guard, mcp};

pub(crate) const MAX_BYTES: usize = 64 * 1024;
const LOOPBACK: &str = "127.0.0.1:";

#[derive(Deserialize, Serialize, sqlx::FromRow)]
#[serde(deny_unknown_fields)]
struct Settings {
    enabled: bool,
    domain: String,
    blocked: Vec<String>,
    allowed: Vec<String>,
}

/// Require the exact name that HTTPS will use. In particular an IP literal,
/// a local-only suffix, a URL shortcut and a second spelling of the same
/// host must never bypass an exact block. The transport separately checks
/// and pins the resolved addresses before connecting.
pub(crate) fn validate(peer: &str) -> Result<(), Fault> {
    if let Some(port) = peer.strip_prefix(LOOPBACK) {
        if port.starts_with('0')
            || !port.bytes().all(|b| b.is_ascii_digit())
            || port.parse::<u16>().is_err()
        {
            return Err(Fault::Invalid);
        }
        return Ok(());
    }
    if peer.len() > 253
        || peer.split('.').any(|label| {
            !(1..=63).contains(&label.len())
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
    {
        return Err(Fault::Invalid);
    }
    let url = mcp::transport::webhook_endpoint(&format!("https://{peer}"))?;
    if !matches!(url.host(), Some(Host::Domain(name)) if name == peer) {
        return Err(Fault::Invalid);
    }
    guard::check(peer)
}

/// Local address lookup only; never authorizes contact with another engine.
pub(crate) async fn domain(db: &mut PgConnection) -> Result<Option<String>, Fault> {
    Ok(
        sqlx::query_scalar("SELECT domain FROM croffle.federation_settings WHERE enabled")
            .fetch_optional(db)
            .await?,
    )
}

/// Hold the decision through the caller's control transaction. Check at
/// dispatch as well as enqueue: policy may have changed while offline.
pub(crate) async fn check(db: &mut PgConnection, peer: &str) -> Result<String, Fault> {
    validate(peer)?;
    let own: String = sqlx::query_scalar(
        "SELECT domain FROM croffle.federation_settings \
         WHERE enabled AND domain <> $1 AND NOT ($1 = ANY(blocked)) \
         AND (cardinality(allowed) = 0 OR $1 = ANY(allowed)) FOR SHARE",
    )
    .bind(peer)
    .fetch_optional(db)
    .await?
    .ok_or(Fault::Forbidden)?;
    if own.starts_with(LOOPBACK) != peer.starts_with(LOOPBACK) {
        return Err(Fault::Forbidden);
    }
    Ok(own)
}

pub(crate) async fn get(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match snapshot(&state, &headers).await {
        Ok(settings) => api::respond(StatusCode::OK, &settings),
        Err(fault) => http::fault(fault),
    }
}

async fn snapshot(state: &AppState, headers: &HeaderMap) -> Result<Settings, Fault> {
    api::device(state, headers).await?;
    sqlx::query_as(
        "SELECT enabled, CASE WHEN manager OR enabled THEN domain ELSE '' END AS domain, \
                CASE WHEN manager THEN blocked ELSE '{}' END AS blocked, \
                CASE WHEN manager THEN allowed ELSE '{}' END AS allowed \
         FROM croffle.federation_settings CROSS JOIN \
             (SELECT role IN ('owner', 'admin') AS manager FROM croffle.users \
              WHERE id = $1 AND provisioned AND NOT suspended) me",
    )
    .bind(state.accounts.id().await?)
    .fetch_optional(state.accounts.control())
    .await?
    .ok_or(Fault::Forbidden)
}

pub(crate) async fn post(
    State(state): State<AppState>,
    Extension(client): Extension<ClientAddr>,
    request: Request,
) -> Response {
    let device = match api::device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let settings = match api::read_json_within(request, MAX_BYTES).await {
        Ok(settings) => settings,
        Err(response) => return response,
    };
    match apply(&state, device, &settings, client).await {
        Ok(()) => api::respond(StatusCode::OK, &settings),
        Err(fault) => http::fault(fault),
    }
}

async fn apply(
    state: &AppState,
    device: i64,
    settings: &Settings,
    client: ClientAddr,
) -> Result<(), Fault> {
    let _pass = state.drain().interactive()?;
    let me = state.accounts.id().await?;
    let mut tx = directory::writer(state, device).await?;
    sqlx::query(
        "SELECT id FROM croffle.users WHERE id = $1 AND provisioned AND NOT suspended \
         AND role IN ('owner', 'admin') FOR SHARE",
    )
    .bind(me)
    .fetch_optional(&mut **tx.control())
    .await?
    .ok_or(Fault::Forbidden)?;

    if settings.enabled || !settings.domain.is_empty() {
        validate(&settings.domain)?;
    }
    if settings.enabled && settings.domain.starts_with(LOOPBACK) && !client.ip().is_loopback() {
        return Err(Fault::Forbidden);
    }
    for peer in settings.blocked.iter().chain(&settings.allowed) {
        validate(peer)?;
    }

    // First activation pins the identity in the same write. Concurrent
    // editors cannot both activate different names or unpin by disabling.
    let update = sqlx::query(
        "UPDATE croffle.federation_settings \
         SET enabled = $1, domain = $2, blocked = $3, allowed = $4, pinned = pinned OR $1 \
         WHERE NOT pinned OR domain = $2",
    )
    .bind(settings.enabled)
    .bind(&settings.domain)
    .bind(&settings.blocked)
    .bind(&settings.allowed)
    .execute(&mut **tx.control())
    .await?;
    if update.rows_affected() == 0 {
        return Err(Fault::Conflict);
    }
    tx.commit().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_authorities_only() {
        let label = "a".repeat(63);
        for valid in ["a-1.example.com", "127.0.0.1:65535"] {
            assert_eq!(validate(valid), Ok(()), "{valid}");
        }
        for invalid in [
            "",
            "localhost",
            "a.localhost",
            "a.local",
            "home.arpa",
            "a.internal",
            "API.example.com",
            "example.com.",
            "example.com:443",
            "a..example.com",
            "-a.example.com",
            "a-.example.com",
            "a_b.example.com",
            "a%2eexample.com",
            "https://example.com",
            "me@example.com",
            "example.com/",
            "example.com?x",
            "example.com#x",
            "example.com\n",
            "127.1",
            "0x7f.0.0.1",
            "[::1]:8080",
            "127.0.0.1",
            "127.0.0.1:0",
            "127.0.0.1:+1",
            "127.0.0.1:01",
            "127.0.0.1:65536",
            "127.0.0.1:80@example.com",
            "127.0.0.2:80",
            &format!("{}.example.com", "x".repeat(64)),
            &[label.as_str(); 4].join("."),
        ] {
            assert_eq!(validate(invalid), Err(Fault::Invalid), "{invalid:?}");
        }
    }
}
