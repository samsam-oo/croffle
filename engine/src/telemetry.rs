//! Telemetry and crash reports: an engine-wide choice and a fixed report.
//!
//! - `GET /api/telemetry` answers `{"enabled":bool,"asked":bool,
//!   "configured":bool}`. Before any device answers, reporting is enabled
//!   but not asked, and nothing is ever sent.
//! - `POST /api/telemetry` `{"enabled":bool}` records the answer for the
//!   whole engine and answers the stored choice in the same form. It may
//!   change at any time. With `"first":true` it applies only while the
//!   question is unanswered; otherwise the stored choice stays as it is.
//!
//! The choice is the `telemetry` key of the engine settings
//! ([`crate::settings`]): a JSON boolean, absent until the first answer.
//! Every stored answer appends a `settings_changed` event naming the key,
//! never the value, so every device sees the change live.
//! - `POST /api/telemetry/report` `{"kind":"app_open"|"app_crash"}` answers
//!   `{"sent":bool}`. The choice is re-read from the database for every
//!   report, so a client that missed an opt-out still sends nothing.
//!
//! The routes need `Authorization: Bearer <key>` of an active device. A
//! report goes out only when [`REPORT_URL`] is set, the question was
//! answered, and reporting is enabled: one `POST` of exactly
//! `{"kind":"<kind>","version":"<engine version>"}`, with nothing taken
//! from the request besides the allowlisted kind. There is no queue and no
//! retry; a collector failure is `unavailable`, and its response, the URL,
//! and transport errors are never read into logs.

use std::ffi::OsString;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgPool;
use url::{Host, Url};

use crate::Fault;
use crate::api::{device, read_json, respond};
use crate::http::{self, AppState};
use crate::settings;

/// Collector endpoint: an absolute `https` URL without credentials or
/// fragment. Unset or empty disables transmission.
pub const REPORT_URL: &str = "CROFFLE_REPORT_URL";
/// Time limit of one report, connection included.
pub const SEND_TIMEOUT: Duration = Duration::from_secs(5);
/// Most reports sent per minute by the whole engine.
pub const MAX_REPORTS_PER_MINUTE: u32 = 30;

const WINDOW: Duration = Duration::from_secs(60);

/// Settings key of the engine-wide choice.
const KEY: &str = "telemetry";

/// Where reports go, if anywhere. The default sends nothing.
#[derive(Clone, Default)]
pub struct Telemetry {
    collector: Option<Arc<Collector>>,
}

struct Collector {
    client: reqwest::Client,
    url: Url,
    /// Start of the current rate window and the reports sent in it.
    window: Mutex<(Instant, u32)>,
}

impl Telemetry {
    /// The collector named by the process environment.
    pub fn configured(client: reqwest::Client) -> Result<Self, Fault> {
        Self::from_lookup(client, |name| std::env::var_os(name))
    }

    /// The collector named by `lookup`, which returns the value of an
    /// environment variable or `None` when it is not set. Anything but an
    /// `https` URL is `Invalid`.
    pub fn from_lookup(
        client: reqwest::Client,
        lookup: impl Fn(&str) -> Option<OsString>,
    ) -> Result<Self, Fault> {
        match lookup(REPORT_URL) {
            None => Ok(Self::default()),
            Some(value) if value.is_empty() => Ok(Self::default()),
            Some(value) => {
                let value = value.into_string().map_err(|_| Fault::Invalid)?;
                Ok(Self::with_url(client, endpoint(&value, false)?))
            }
        }
    }

    /// The collector at `url`: an `https` URL, or a loopback `http` URL
    /// for mock collectors in tests.
    pub fn new(client: reqwest::Client, url: &str) -> Result<Self, Fault> {
        Ok(Self::with_url(client, endpoint(url, true)?))
    }

    fn with_url(client: reqwest::Client, url: Url) -> Self {
        Self {
            collector: Some(Arc::new(Collector {
                client,
                url,
                window: Mutex::new((Instant::now(), 0)),
            })),
        }
    }

    /// Sends `kind` when allowed; `Ok(false)` means nothing was sent.
    async fn report(&self, pool: &PgPool, kind: Kind) -> Result<bool, Fault> {
        let Some(collector) = &self.collector else {
            return Ok(false);
        };
        let choice = Choice::load(pool).await?;
        if !(choice.asked && choice.enabled) {
            return Ok(false);
        }
        collector.admit()?;
        let sent = collector
            .client
            .post(collector.url.clone())
            .timeout(SEND_TIMEOUT)
            .json(&Report {
                kind,
                version: env!("CARGO_PKG_VERSION"),
            })
            .send()
            .await;
        match sent {
            Ok(response) if response.status().is_success() => Ok(true),
            Ok(response) => {
                tracing::warn!(
                    telemetry.status = response.status().as_u16(),
                    "telemetry collector refused a report"
                );
                Err(Fault::Unavailable)
            }
            Err(_) => {
                tracing::warn!("telemetry collector unreachable");
                Err(Fault::Unavailable)
            }
        }
    }
}

impl Collector {
    /// Counts one report against the engine-wide rate limit.
    fn admit(&self) -> Result<(), Fault> {
        let mut window = self.window.lock().unwrap_or_else(PoisonError::into_inner);
        if window.0.elapsed() >= WINDOW {
            *window = (Instant::now(), 0);
        }
        if window.1 >= MAX_REPORTS_PER_MINUTE {
            return Err(Fault::Limited);
        }
        window.1 += 1;
        Ok(())
    }
}

/// A collector URL: `https` (or loopback `http` when `loopback_http`),
/// without credentials or fragment.
fn endpoint(raw: &str, loopback_http: bool) -> Result<Url, Fault> {
    let url = Url::parse(raw).map_err(|_| Fault::Invalid)?;
    let loopback = match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        _ => false,
    };
    let scheme = url.scheme() == "https" || (loopback_http && loopback && url.scheme() == "http");
    if !scheme
        || url.host_str().is_none_or(str::is_empty)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(Fault::Invalid);
    }
    Ok(url)
}

/// The engine-wide answer; no setting means not asked yet.
#[derive(Serialize)]
struct Choice {
    enabled: bool,
    asked: bool,
}

impl Choice {
    async fn load(pool: &PgPool) -> Result<Self, Fault> {
        Self::from_setting(settings::get(pool, KEY).await?)
    }

    fn from_setting(value: Option<Value>) -> Result<Self, Fault> {
        match value {
            None => Ok(Self {
                enabled: true,
                asked: false,
            }),
            Some(Value::Bool(enabled)) => Ok(Self {
                enabled,
                asked: true,
            }),
            // The registry stores only booleans here; anything else must not
            // be read as consent.
            Some(_) => Err(Fault::Unavailable),
        }
    }
}

#[derive(Serialize)]
struct Status {
    #[serde(flatten)]
    choice: Choice,
    configured: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    enabled: bool,
    /// Applies only while the question is still unanswered, so a stale
    /// first-use prompt cannot undo another device's answer.
    #[serde(default)]
    first: bool,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    AppOpen,
    AppCrash,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReportRequest {
    kind: Kind,
}

/// The whole document sent to the collector.
#[derive(Serialize)]
struct Report {
    kind: Kind,
    version: &'static str,
}

#[derive(Serialize)]
struct Sent {
    sent: bool,
}

/// `GET /api/telemetry`.
pub(crate) async fn get(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let status = async {
        device(&state, &headers).await?;
        status(&state).await
    };
    match status.await {
        Ok(status) => respond(StatusCode::OK, &status),
        Err(fault) => http::fault(fault),
    }
}

/// The choice as [`get`] answers it.
pub(crate) async fn status(state: &AppState) -> Result<impl Serialize, Fault> {
    Ok(Status {
        choice: Choice::load(&state.pool).await?,
        configured: state.telemetry.collector.is_some(),
    })
}

/// `POST /api/telemetry`.
pub(crate) async fn set(State(state): State<AppState>, request: Request) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let Answer { enabled, first } = match read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    let saved = async {
        let mut tx = state.pool.begin().await?;
        let written = settings::put(&mut tx, device, KEY, &Value::Bool(enabled), first).await?;
        // Under a concurrent first answer the loser reads the winner's
        // committed choice here.
        let choice = Choice::from_setting(settings::read_in(&mut tx, KEY).await?)?;
        tx.commit().await?;
        if written {
            state.events.notify();
        }
        Ok::<_, Fault>(choice)
    };
    match saved.await {
        Ok(choice) => respond(
            StatusCode::OK,
            &Status {
                choice,
                configured: state.telemetry.collector.is_some(),
            },
        ),
        Err(fault) => http::fault(fault),
    }
}

/// `POST /api/telemetry/report`.
pub(crate) async fn report(State(state): State<AppState>, request: Request) -> Response {
    if let Err(fault) = device(&state, request.headers()).await {
        return http::fault(fault);
    }
    let ReportRequest { kind } = match read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    match state.telemetry.report(&state.pool, kind).await {
        Ok(sent) => respond(StatusCode::OK, &Sent { sent }),
        Err(fault) => http::fault(fault),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn production_collectors_are_https_only() {
        for good in [
            "https://reports.example.com/v1/report",
            "https://reports.example.com:8443/report?source=engine",
        ] {
            for loopback_http in [false, true] {
                assert_eq!(
                    endpoint(good, loopback_http).map(String::from),
                    Ok(good.to_owned())
                );
            }
        }
        for loopback in ["http://127.0.0.1:9000/report", "http://[::1]:9000/report"] {
            assert_eq!(endpoint(loopback, false), Err(Fault::Invalid), "{loopback}");
            assert_eq!(
                endpoint(loopback, true).map(String::from),
                Ok(loopback.to_owned())
            );
        }
        for bad in [
            "http://reports.example.com/report",
            "http://localhost:9000/report",
            "https://user@reports.example.com/report",
            "https://user:pass@reports.example.com/report",
            "https://reports.example.com/report#frag",
            "ftp://reports.example.com/report",
            "file:///tmp/report",
            "reports.example.com/report",
            "not a url",
        ] {
            for loopback_http in [false, true] {
                assert_eq!(endpoint(bad, loopback_http), Err(Fault::Invalid), "{bad}");
            }
        }
    }

    #[test]
    fn the_report_carries_only_kind_and_version() {
        let report = serde_json::to_string(&Report {
            kind: Kind::AppCrash,
            version: "1.2.3",
        })
        .expect("serializable");
        assert_eq!(report, r#"{"kind":"app_crash","version":"1.2.3"}"#);
    }
}
