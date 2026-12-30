//! Installation identity and exact peer policy. A device selects its own
//! workspace for authentication, never the primary workspace that owns this policy.

use axum::extract::{Extension, Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use url::Host;

use crate::accounts::{directory, social};
use crate::http::{self, AppState};
use crate::ingress::ClientAddr;
use crate::{Fault, api, guard, mcp, people};

pub(crate) const MAX_BYTES: usize = 64 * 1024;
const LOOPBACK: &str = "127.0.0.1:";

#[derive(Deserialize, Serialize, sqlx::FromRow)]
#[serde(deny_unknown_fields)]
struct Settings {
    enabled: bool,
    domain: String,
    blocked: Vec<String>,
    allowed: Vec<String>,
    /// The domain this editor last loaded. Without it a request can keep a
    /// domain that was ever enabled, not change it.
    #[serde(default, skip_serializing)]
    #[sqlx(skip)]
    from: Option<String>,
    /// The editor knows what the change ends ([`Relations`]).
    #[serde(default, skip_serializing)]
    #[sqlx(skip)]
    confirm: bool,
}

/// What another domain ends, across all accounts of this installation.
#[derive(sqlx::FromRow)]
struct Relations {
    friends: i64,
    requests: i64,
    chats: i64,
}

enum Refusal {
    Fault(Fault),
    Unconfirmed(Relations),
}

impl From<Fault> for Refusal {
    fn from(fault: Fault) -> Self {
        Self::Fault(fault)
    }
}

impl From<sqlx::Error> for Refusal {
    fn from(error: sqlx::Error) -> Self {
        Self::Fault(error.into())
    }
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
        Err(Refusal::Fault(fault)) => http::fault(fault),
        Err(Refusal::Unconfirmed(Relations {
            friends,
            requests,
            chats,
        })) => api::respond(
            StatusCode::CONFLICT,
            &json!({"error":"domain_in_use", "friends":friends, "requests":requests, "chats":chats}),
        ),
    }
}

async fn relations(db: &mut PgConnection) -> Result<Relations, Fault> {
    Ok(sqlx::query_as(
        "SELECT f.friends, f.pending + (SELECT count(*) FROM croffle.social_requests WHERE expires > now()) AS requests, \
                (SELECT count(*) FROM croffle.local_rooms r WHERE status = 'active' AND (origin IS NOT NULL OR EXISTS ( \
                    SELECT FROM croffle.local_members m JOIN croffle.remote_people p ON p.id = m.user_id \
                    WHERE m.room = r.id AND NOT m.departed))) AS chats \
         FROM (SELECT count(*) FILTER (WHERE accepted) AS friends, count(*) FILTER (WHERE NOT accepted) AS pending \
               FROM croffle.friends WHERE remote_ticket IS NOT NULL) f",
    )
    .fetch_one(db)
    .await?)
}

/// Peers know our accounts by ID and domain, so under another name they are
/// strangers. The caller's lock on the policy keeps out new relations and
/// deliveries. Changes that need no policy (a removal, a departure, a closure)
/// touch rows that the first two steps wait for: take what they queued last.
/// The cursors stay, so that a name that comes back continues its order.
async fn sever(db: &mut PgConnection) -> Result<(), Fault> {
    social::sever(db).await?;
    people::sever(db).await?;
    sqlx::query("DELETE FROM croffle.federation_outbox")
        .execute(db)
        .await?;
    Ok(())
}

async fn apply(
    state: &AppState,
    device: i64,
    settings: &Settings,
    client: ClientAddr,
) -> Result<(), Refusal> {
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
        return Err(Fault::Forbidden.into());
    }
    for peer in settings.blocked.iter().chain(&settings.allowed) {
        validate(peer)?;
    }

    let recipients: Vec<(String, bool)> = sqlx::query_as(
        "SELECT u.id, u.role IN ('owner', 'admin') FROM croffle.users u \
         WHERE u.provisioned AND NOT u.suspended AND (u.role IN ('owner', 'admin') \
           OR EXISTS (SELECT FROM croffle.social_links l WHERE l.me = u.id))",
    )
    .fetch_all(&mut **tx.control())
    .await?;

    // First activation pins the identity in the same write. From then on only
    // an editor that knows the current name can replace it. Repeating a change
    // whose answer was lost is not a second one.
    let (domain, pinned): (String, bool) =
        sqlx::query_as("SELECT domain, pinned FROM croffle.federation_settings FOR UPDATE")
            .fetch_one(&mut **tx.control())
            .await?;
    if settings.domain != domain {
        if settings
            .from
            .as_ref()
            .map_or(pinned, |from| *from != domain)
        {
            return Err(Fault::Conflict.into());
        }
        if pinned {
            if settings.domain.is_empty() {
                return Err(Fault::Invalid.into());
            }
            let ends = relations(tx.control()).await?;
            if !settings.confirm && ends.friends + ends.requests + ends.chats > 0 {
                return Err(Refusal::Unconfirmed(ends));
            }
            sever(tx.control()).await?;
        }
    }
    sqlx::query(
        "UPDATE croffle.federation_settings \
         SET enabled = $1, domain = $2, blocked = $3, allowed = $4, pinned = pinned OR $1",
    )
    .bind(settings.enabled)
    .bind(&settings.domain)
    .bind(&settings.blocked)
    .bind(&settings.allowed)
    .execute(&mut **tx.control())
    .await?;
    tx.commit().await?;
    for (participant, manager) in recipients {
        if manager {
            state
                .accounts
                .changed(&participant, croffle_proto::v1::RpcMethod::FederationGet);
        }
        state
            .accounts
            .changed(&participant, croffle_proto::v1::RpcMethod::SocialGet);
    }
    Ok(())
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
