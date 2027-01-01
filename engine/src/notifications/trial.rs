//! A test push that the user asks for, to the calling device alone
//! (ADR 0393). It takes the transport, encryption and expiry rules of real
//! alerts but is about no event: delivery policy, foreground views, receipts,
//! cursors and withheld alerts neither stop it nor learn of it. It is tried
//! once and never queued.
//!
//! Installed apps know no kind for it, so it goes as an open-only `inbox`
//! alert with fixed text. Without a preview key an app can only show the
//! gateway's generic wording for that kind.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::Extension;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use tokio::time::{self, Instant};

use super::content::Alert;
use super::{Credential, Due, Language, Service, extras, forget};
use crate::api::{device, read_json, respond};
use crate::db::PgPool;
use crate::http::{self, AppState};
use crate::ingress::ClientAddr;
use crate::{Fault, auth};

/// Longest wait for the push service: someone watches for the answer.
const SEND_WAIT: Duration = Duration::from_secs(10);
/// Upper bound for one request: [`super::Timing::leave`], [`SEND_WAIT`] and
/// the database.
pub(crate) const TIMEOUT: Duration = Duration::from_secs(25);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Transport {
    /// Web Push rather than the gateway.
    web: bool,
}

/// Never says that the device showed it, which nothing here can know.
#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "result", rename_all = "snake_case")]
enum Outcome {
    /// `generic` when the device cannot show the text of the test.
    Sent {
        generic: bool,
    },
    NotConfigured,
    NotEnabled,
    /// The push service no longer takes this registration; it is removed.
    Gone,
    Refused,
    /// A passing failure of the push service or the way to it.
    Unavailable,
    /// Whole seconds until this device may send another.
    TooSoon {
        retry_after: u64,
    },
}

impl Outcome {
    fn of(due: &Due, status: StatusCode, generic: bool) -> Self {
        if status.is_success() {
            Self::Sent { generic }
        } else if due.expired(status) {
            Self::Gone
        } else if status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
            Self::Unavailable
        } else {
            Self::Refused
        }
    }
}

/// When each device last had a test sent, in this process only.
#[derive(Default)]
pub(super) struct Trials(Mutex<HashMap<i64, Instant>>);

impl Trials {
    /// Takes the device's turn, or answers how long until its next one.
    fn reserve(&self, device: i64, interval: Duration) -> Option<Duration> {
        let mut sent = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        sent.retain(|_, at| at.elapsed() < interval);
        if let Some(at) = sent.get(&device) {
            return Some(interval.saturating_sub(at.elapsed()));
        }
        sent.insert(device, Instant::now());
        None
    }
}

fn alert(binding: String, language: Language) -> Alert {
    Alert {
        body: language.texts().test_alert.into(),
        ..extras::alert(binding, language)
    }
}

impl Service {
    async fn registration(
        &self,
        pool: &PgPool,
        device: i64,
        web: bool,
    ) -> Result<Option<Due>, Fault> {
        Ok(sqlx::query_as(
            "SELECT device_id, web_push, generation, push_only FROM croffle.notifications \
             WHERE device_id = $1 AND web_push = $2 AND scope = $3",
        )
        .bind(device)
        .bind(web)
        .bind(self.scope(web))
        .fetch_optional(pool)
        .await?)
    }

    async fn trial(&self, pool: &PgPool, due: &Due) -> Result<Outcome, Fault> {
        if due.push_only && !due.web_push {
            // The phone apps show no push while they are open.
            time::sleep(self.timing.leave).await;
        }
        let Some((binding, language)) = self.recipient(pool, due).await? else {
            return Ok(Outcome::NotEnabled);
        };
        let Some(credential) = self.credential(pool, due).await? else {
            return Ok(Outcome::NotEnabled);
        };
        let generic = matches!(credential, Credential::Apple(_));
        let id = hex::encode(auth::secret()?);
        let alert = async { Ok(alert(binding, language)) };
        let push = self.push(&credential, &id, extras::KIND, language, alert);
        // Never log transport errors: they could contain a URL.
        let Ok(Ok(response)) = time::timeout(SEND_WAIT, push).await else {
            return Ok(Outcome::Unavailable);
        };
        let outcome = Outcome::of(due, response.status(), generic);
        match outcome {
            Outcome::Gone => forget(pool, due).await?,
            Outcome::Refused => tracing::warn!(
                notifications.status = response.status().as_u16(),
                "the push service refused a test notification"
            ),
            _ => {}
        }
        Ok(outcome)
    }
}

/// `NotificationTest`, `{"web":bool}`: sends one to the calling device and
/// answers with its [`Outcome`].
pub(crate) async fn send(
    State(state): State<AppState>,
    Extension(client): Extension<ClientAddr>,
    request: Request,
) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let Transport { web } = match read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    let outcome = async {
        let service = state.notifications.service.as_ref();
        let Some(service) =
            service.filter(|service| service.scope(web).is_some() && (!web || client.https()))
        else {
            return Ok(Outcome::NotConfigured);
        };
        let Some(due) = service.registration(&state.pool, device, web).await? else {
            return Ok(Outcome::NotEnabled);
        };
        if let Some(wait) = service.trials.reserve(device, service.timing.trial_every) {
            return Ok(Outcome::TooSoon {
                retry_after: wait.as_secs() + 1,
            });
        }
        // A phone that leaves the app may drop the connection, and with it
        // this request, before anything is sent.
        let (service, pool) = (Arc::clone(service), state.pool.clone());
        tokio::spawn(async move { service.trial(&pool, &due).await })
            .await
            .map_err(|_| Fault::Unavailable)?
    };
    match outcome.await {
        Ok(outcome) => respond(StatusCode::OK, &outcome),
        Err(fault) => http::fault(fault),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::notifications::web_payload;

    /// The browser integration tests never reach a push service, so its
    /// answers are checked here.
    #[test]
    fn each_transport_ends_a_registration_by_its_own_rules() {
        let of = |web_push, status| {
            let due = Due {
                device_id: 1,
                web_push,
                generation: "1".repeat(64),
                push_only: false,
            };
            let outcome = Outcome::of(&due, status, false);
            serde_json::to_value(outcome).expect("JSON")["result"].clone()
        };
        for (status, web, gateway) in [
            (StatusCode::CREATED, "sent", "sent"),
            (StatusCode::GONE, "gone", "gone"),
            (StatusCode::NOT_FOUND, "gone", "refused"),
            (StatusCode::UNAUTHORIZED, "refused", "gone"),
            (StatusCode::BAD_REQUEST, "refused", "refused"),
            (StatusCode::TOO_MANY_REQUESTS, "unavailable", "unavailable"),
            (StatusCode::BAD_GATEWAY, "unavailable", "unavailable"),
        ] {
            assert_eq!(of(true, status), web, "Web Push {status}");
            assert_eq!(of(false, status), gateway, "gateway {status}");
        }
    }

    #[test]
    fn a_browser_gets_an_inbox_alert_with_only_the_fixed_text() {
        let binding = "b".repeat(32);
        let payload = web_payload("id", &alert(binding.clone(), Language::Ko), Language::Ko);
        let payload: Value =
            serde_json::from_slice(&payload.expect("payload")).expect("Web Push JSON");
        assert_eq!(
            payload,
            json!({
                "id": "id", "language": "ko", "kind": "answer_needed", "session_id": "inbox",
                "binding": binding, "title": "Croffle", "body": Language::Ko.texts().test_alert,
            })
        );
    }

    #[test]
    fn the_interval_is_per_device_and_ends() {
        let trials = Trials::default();
        let interval = Duration::from_secs(3600);
        assert_eq!(trials.reserve(1, interval), None);
        let wait = trials.reserve(1, interval).expect("too soon");
        assert!(wait <= interval && !wait.is_zero());
        assert_eq!(trials.reserve(2, interval), None);
        assert_eq!(trials.reserve(1, Duration::ZERO), None);
    }
}
