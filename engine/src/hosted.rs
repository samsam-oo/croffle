//! Optional login to a hosted OLLO service, used only for push alerts.
//!
//! The service contract is a **proposal**: no real service is known or
//! called, and nothing is configured by default. `CROFFLE_OLLO_URL` names
//! the service's HTTPS origin; unset or empty leaves the engine unconfigured
//! and without network use. The engine then:
//!
//! - exchanges an operator-entered one-use code once:
//!   `POST <origin>/v1/engine/login` `{"code":"…"}` answering
//!   `{"token":"<session token>"}`;
//! - sends a fixed alert with `Authorization: Bearer <session token>` for each
//!   new pending approval: `POST <origin>/v1/engine/push`
//!   `{"kind":"approval_requested"}`, with no IDs, text, or device data;
//! - on logout drops the session first, then sends
//!   `POST <origin>/v1/engine/logout` `{}` with the bearer once.
//!
//! The session lives in memory only, so a restart logs out. It is bound to
//! the device that logged in: once that device is revoked, or the service
//! rejects the session, it ends. Alerts cover only approvals requested after
//! login and still pending when sent; each is tried once, never retried or
//! backfilled.
//!
//! Routes, for active devices only (see [`crate::api`] for the shared body
//! and error rules):
//!
//! - `GET /api/hosted` answers `{"configured":bool,"logged_in":bool}`;
//! - `POST /api/hosted/login` `{"code":"…"}` answers the same status. The
//!   code is 1 to 128 of `A-Z a-z 0-9 - _`. A rejected code is `forbidden`,
//!   an existing session `conflict`, an unconfigured or failing service
//!   `unavailable`;
//! - `POST /api/hosted/logout` `{}` answers the status, logged out.
//!
//! Codes and tokens are never logged or answered.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use url::{Host, Url};
use zeroize::Zeroizing;

use crate::Fault;
use crate::api::{device, read_json, respond};
use crate::auth::Kind;
use crate::http::{self, AppState};
use crate::outbound;

/// Environment variable naming the service's HTTPS origin.
const ORIGIN_VAR: &str = "CROFFLE_OLLO_URL";

const MAX_CODE_BYTES: usize = 128;
const MIN_TOKEN_BYTES: usize = 16;
const MAX_TOKEN_BYTES: usize = 512;

/// Fallback check for new events while logged in; wake-ups come sooner.
const POLL: Duration = Duration::from_secs(2);

/// The only alert ever sent.
const ALERT: &str = "approval_requested";

/// Handle to the optional service; the default is unconfigured.
#[derive(Clone, Default)]
pub struct Hosted {
    service: Option<Arc<Service>>,
}

struct Service {
    client: reqwest::Client,
    login: Url,
    push: Url,
    logout: Url,
    slot: Mutex<Slot>,
}

/// The current session, if any. `epoch` changes with every login and
/// logout, so a late login result or alert never revives an ended session.
#[derive(Default)]
struct Slot {
    epoch: u64,
    session: Option<Session>,
}

#[derive(Clone)]
struct Session {
    epoch: u64,
    /// The device that logged in.
    device: i64,
    /// Event cursor at login: older events never alert.
    since: i64,
    token: Zeroizing<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Login {
    code: String,
}

/// The only accepted body of `POST /api/hosted/logout`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Logout {}

#[derive(Serialize)]
struct Status {
    configured: bool,
    logged_in: bool,
}

impl Hosted {
    /// The service named by `CROFFLE_OLLO_URL`, or unconfigured when it is
    /// unset or empty. Anything but an HTTPS origin is `Invalid`.
    pub fn configured(client: reqwest::Client) -> Result<Self, Fault> {
        match std::env::var_os(ORIGIN_VAR) {
            None => Ok(Self::default()),
            Some(raw) if raw.is_empty() => Ok(Self::default()),
            Some(raw) => {
                let raw = raw.into_string().map_err(|_| Fault::Invalid)?;
                Self::with_origin(client, origin(&raw, false)?)
            }
        }
    }

    /// The service at `origin`: an HTTPS origin, or a loopback `http`
    /// origin for mock services in tests.
    pub fn new(client: reqwest::Client, origin_url: &str) -> Result<Self, Fault> {
        Self::with_origin(client, origin(origin_url, true)?)
    }

    fn with_origin(client: reqwest::Client, origin: Url) -> Result<Self, Fault> {
        let endpoint = |path: &str| origin.join(path).map_err(|_| Fault::Invalid);
        Ok(Self {
            service: Some(Arc::new(Service {
                login: endpoint("v1/engine/login")?,
                push: endpoint("v1/engine/push")?,
                logout: endpoint("v1/engine/logout")?,
                client,
                slot: Mutex::default(),
            })),
        })
    }

    /// Spawns the alert task when configured.
    pub fn start(&self, state: AppState) {
        if let Some(service) = self.service.clone() {
            tokio::spawn(async move { service.run(state).await });
        }
    }

    async fn status(&self, state: &AppState) -> Result<Status, Fault> {
        let logged_in = match &self.service {
            Some(service) => service.active(state).await?.is_some(),
            None => false,
        };
        Ok(Status {
            configured: self.service.is_some(),
            logged_in,
        })
    }
}

impl Service {
    fn slot(&self) -> std::sync::MutexGuard<'_, Slot> {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The session, ended first if its device is no longer active.
    async fn active(&self, state: &AppState) -> Result<Option<Session>, Fault> {
        let session = self.slot().session.clone();
        let Some(session) = session else {
            return Ok(None);
        };
        match state.auth.check(session.device, Kind::Device).await {
            Ok(()) => Ok(Some(session)),
            Err(Fault::Unauthorized | Fault::Forbidden) => {
                if let Some(ended) = self.end(Some(session.epoch)) {
                    self.revoke(ended.token);
                }
                Ok(None)
            }
            Err(fault) => Err(fault),
        }
    }

    /// Takes the session, only if it is still the one from `epoch` when
    /// given.
    fn end(&self, epoch: Option<u64>) -> Option<Session> {
        let mut slot = self.slot();
        if epoch.is_some_and(|epoch| slot.session.as_ref().is_none_or(|s| s.epoch != epoch)) {
            return None;
        }
        let ended = slot.session.take();
        slot.epoch += 1;
        ended
    }

    async fn login(&self, state: &AppState, device: i64, code: &str) -> Result<(), Fault> {
        if self.active(state).await?.is_some() {
            return Err(Fault::Conflict);
        }
        let epoch = self.slot().epoch;
        let since = state.events.latest().await?;
        let request = self
            .client
            .post(self.login.clone())
            .json(&serde_json::json!({ "code": code }));
        let token = match outbound::json(request).await {
            Ok(answer) => answer
                .get("token")
                .and_then(serde_json::Value::as_str)
                .filter(|token| valid_token(token))
                .map(|token| Zeroizing::new(token.to_owned()))
                .ok_or(Fault::Unavailable)?,
            Err(Fault::Unauthorized) => return Err(Fault::Forbidden),
            Err(Fault::Limited) => return Err(Fault::Limited),
            Err(_) => return Err(Fault::Unavailable),
        };
        let mut slot = self.slot();
        if slot.epoch != epoch || slot.session.is_some() {
            drop(slot);
            self.revoke(token);
            return Err(Fault::Conflict);
        }
        slot.epoch += 1;
        slot.session = Some(Session {
            epoch: slot.epoch,
            device,
            since,
            token,
        });
        Ok(())
    }

    /// Tells the service once, in the background, that `token` is done.
    fn revoke(&self, token: Zeroizing<String>) {
        let request = self
            .client
            .post(self.logout.clone())
            .bearer_auth(token.as_str())
            .json(&serde_json::json!({}));
        tokio::spawn(async move {
            if let Err(fault) = outbound::json(request).await {
                tracing::warn!(fault = fault.code(), "hosted logout failed");
            }
        });
    }

    async fn run(&self, state: AppState) {
        let mut wake = state.events.subscribe();
        let mut cursor = None;
        loop {
            if let Err(fault) = self.alert(&state, &mut cursor).await {
                tracing::warn!(fault = fault.code(), "hosted alert check failed");
            }
            tokio::select! {
                // Lagging still wakes; the sender lives as long as `state`.
                _ = wake.recv() => {}
                () = tokio::time::sleep(POLL) => {}
            }
        }
    }

    /// Alerts once for each pending approval requested since the last call
    /// of the same session. `cursor` is (epoch, last seen event) and moves
    /// past every event before it is acted on, so nothing is retried.
    async fn alert(&self, state: &AppState, cursor: &mut Option<(u64, i64)>) -> Result<(), Fault> {
        loop {
            let Some(session) = self.active(state).await? else {
                *cursor = None;
                return Ok(());
            };
            let after = match *cursor {
                Some((epoch, after)) if epoch == session.epoch => after,
                _ => session.since,
            };
            let page = state.events.page(after).await?;
            if page.is_empty() {
                *cursor = Some((session.epoch, after));
                return Ok(());
            }
            for event in page {
                *cursor = Some((session.epoch, event.cursor));
                if event.kind != ALERT || !pending(state, event.approval_id).await? {
                    continue;
                }
                match self.active(state).await? {
                    Some(current) if current.epoch == session.epoch => self.push(&current).await,
                    _ => return Ok(()),
                }
            }
        }
    }

    async fn push(&self, session: &Session) {
        let request = self
            .client
            .post(self.push.clone())
            .bearer_auth(session.token.as_str())
            .json(&serde_json::json!({ "kind": ALERT }));
        match outbound::json(request).await {
            Ok(_) => {}
            Err(Fault::Unauthorized) => {
                self.end(Some(session.epoch));
                tracing::warn!("hosted session rejected; logged out");
            }
            Err(fault) => tracing::warn!(fault = fault.code(), "hosted push failed"),
        }
    }
}

async fn pending(state: &AppState, approval: i64) -> Result<bool, Fault> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.approvals WHERE id = $1 AND state = 'pending')",
    )
    .bind(approval)
    .fetch_one(&state.pool)
    .await?)
}

/// An origin URL: HTTPS (or loopback `http` when `loopback_http`), with a
/// host and nothing but an empty path.
fn origin(raw: &str, loopback_http: bool) -> Result<Url, Fault> {
    let url = Url::parse(raw).map_err(|_| Fault::Invalid)?;
    let loopback = match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        Some(Host::Domain(_)) => false,
        None => return Err(Fault::Invalid),
    };
    let scheme_ok =
        url.scheme() == "https" || (loopback_http && loopback && url.scheme() == "http");
    if !scheme_ok
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(Fault::Invalid);
    }
    Ok(url)
}

fn valid_code(code: &str) -> bool {
    (1..=MAX_CODE_BYTES).contains(&code.len())
        && code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn valid_token(token: &str) -> bool {
    (MIN_TOKEN_BYTES..=MAX_TOKEN_BYTES).contains(&token.len())
        && token.bytes().all(|b| b.is_ascii_graphic())
}

/// `GET /api/hosted`.
pub(crate) async fn status(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let status = async {
        device(&state, &headers).await?;
        state.hosted.status(&state).await
    };
    match status.await {
        Ok(status) => respond(StatusCode::OK, &status),
        Err(fault) => http::fault(fault),
    }
}

/// `POST /api/hosted/login`.
pub(crate) async fn login(State(state): State<AppState>, request: Request) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let body: Login = match read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    let code = Zeroizing::new(body.code);
    let result = async {
        if !valid_code(&code) {
            return Err(Fault::Invalid);
        }
        let service = state.hosted.service.as_ref().ok_or(Fault::Unavailable)?;
        service.login(&state, device, &code).await?;
        state.hosted.status(&state).await
    };
    match result.await {
        Ok(status) => respond(StatusCode::OK, &status),
        Err(fault) => http::fault(fault),
    }
}

/// `POST /api/hosted/logout`.
pub(crate) async fn logout(State(state): State<AppState>, request: Request) -> Response {
    if let Err(fault) = device(&state, request.headers()).await {
        return http::fault(fault);
    }
    let Logout {} = match read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    if let Some(service) = &state.hosted.service
        && let Some(ended) = service.end(None)
    {
        service.revoke(ended.token);
    }
    respond(
        StatusCode::OK,
        &Status {
            configured: state.hosted.service.is_some(),
            logged_in: false,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origins_are_https_without_extras() {
        let origin_of = |raw| origin(raw, false).map(String::from);
        assert_eq!(
            origin_of("https://push.example.com"),
            Ok("https://push.example.com/".to_owned())
        );
        assert!(origin_of("https://push.example.com:8443/").is_ok());
        for raw in [
            "",
            "push.example.com",
            "http://push.example.com",
            "http://127.0.0.1:9",
            "https://user@push.example.com",
            "https://user:pw@push.example.com",
            "https://push.example.com/api",
            "https://push.example.com/?a=b",
            "https://push.example.com/#x",
            "file:///tmp/x",
        ] {
            assert_eq!(origin_of(raw), Err(Fault::Invalid), "{raw}");
        }
        assert!(origin("http://127.0.0.1:9", true).is_ok());
        assert!(origin("http://[::1]:9", true).is_ok());
        assert_eq!(
            origin("http://push.example.com", true).map(String::from),
            Err(Fault::Invalid)
        );
    }

    #[test]
    fn codes_and_tokens_are_bounded() {
        assert!(valid_code("Ab-9_z"));
        assert!(valid_code(&"a".repeat(MAX_CODE_BYTES)));
        for code in ["", "a b", "a\n", "a/b", "é"] {
            assert!(!valid_code(code), "{code:?}");
        }
        assert!(!valid_code(&"a".repeat(MAX_CODE_BYTES + 1)));
        assert!(valid_token(&"t".repeat(MIN_TOKEN_BYTES)));
        assert!(!valid_token(&"t".repeat(MIN_TOKEN_BYTES - 1)));
        assert!(!valid_token(&"t".repeat(MAX_TOKEN_BYTES + 1)));
        assert!(!valid_token("token with spaces inside"));
    }
}
