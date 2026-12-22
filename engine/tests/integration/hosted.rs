//! Optional hosted login and push against a loopback mock service: the
//! device boundary, the one-use code exchange, alerts only for approvals
//! requested while logged in (none for risky actions the default automatic
//! approval mode releases), and logout, revocation, or a rejected session
//! stopping them.

use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use croffle_engine::ai::Ai;
use croffle_engine::auth::{Auth, Kind};
use croffle_engine::channels::Channels;
use croffle_engine::chat::Chat;
use croffle_engine::config::ApprovalMode;
use croffle_engine::events::Events;
use croffle_engine::hosted::Hosted;
use croffle_engine::ingress::IngressPolicy;
use croffle_engine::nodes::Hub;
use croffle_engine::{db, http, outbound};
use sqlx::PgPool;
use tokio::sync::mpsc;

use crate::support::{self, RawResponse, TestDb, TestServer};

const JSON: &str = "Content-Type: application/json";
/// Deletes a path: the classifier holds it for approval.
const RISKY: &str = "/run rm -rf /srv/data";
const CALL_TIMEOUT: Duration = Duration::from_secs(15);

/// One request the mock service received.
#[derive(Debug, PartialEq)]
struct Call {
    path: String,
    bearer: Option<String>,
    body: String,
}

/// Accepts each `one-use-code-*` once, issues numbered placeholder tokens,
/// and accepts pushes from live tokens unless told to reject them.
#[derive(Default)]
struct Mock {
    used: Mutex<HashSet<String>>,
    revoked: Mutex<HashSet<String>>,
    issued: AtomicU32,
    reject_push: AtomicBool,
    calls: Mutex<Option<mpsc::UnboundedSender<Call>>>,
}

fn token(n: u32) -> String {
    format!("mock-session-{n:04}-placeholder")
}

async fn mock(
    State(mock): State<Arc<Mock>>,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::to_owned);
    let body = String::from_utf8_lossy(&body).into_owned();
    let path = uri.path().to_owned();
    let live = bearer.as_ref().is_some_and(|bearer| {
        bearer.starts_with("mock-session-") && !mock.revoked.lock().expect("lock").contains(bearer)
    });
    let answer = match path.as_str() {
        "/v1/engine/login" => {
            let code: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
            let code = code["code"].as_str().unwrap_or_default().to_owned();
            if code.starts_with("one-use-code-") && mock.used.lock().expect("lock").insert(code) {
                let n = mock.issued.fetch_add(1, Ordering::SeqCst) + 1;
                Ok(format!(r#"{{"token":"{}"}}"#, token(n)))
            } else {
                Err(StatusCode::UNAUTHORIZED)
            }
        }
        "/v1/engine/push" if live && !mock.reject_push.load(Ordering::SeqCst) => Ok("{}".into()),
        "/v1/engine/logout" if live => {
            if let Some(bearer) = &bearer {
                mock.revoked.lock().expect("lock").insert(bearer.clone());
            }
            Ok("{}".into())
        }
        "/v1/engine/push" | "/v1/engine/logout" => Err(StatusCode::UNAUTHORIZED),
        _ => Err(StatusCode::NOT_FOUND),
    };
    if let Some(calls) = mock.calls.lock().expect("lock").as_ref() {
        // Fails only once the test stopped listening, while shutting down.
        calls.send(Call { path, bearer, body }).ok();
    }
    match answer {
        Ok(json) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/json")],
            json,
        )
            .into_response(),
        Err(status) => (status, [(header::CONTENT_TYPE, "application/json")], "{}").into_response(),
    }
}

struct Fixture {
    db: TestDb,
    pool: PgPool,
    auth: Auth,
    chat: Chat,
    engine: TestServer,
    service: Option<(TestServer, Arc<Mock>, mpsc::UnboundedReceiver<Call>)>,
}

impl Fixture {
    /// An engine whose risky actions wait for a device's decision, with a
    /// mock service when `configured`.
    async fn start(configured: bool) -> Self {
        let db = TestDb::create().await;
        let pool = db.pool().await;
        db::migrate(&pool).await.expect("migrate test database");
        let mut state = http::AppState::new(pool.clone()).with_approval_mode(ApprovalMode::Manual);
        let service = if configured {
            let mock = Arc::new(Mock::default());
            let (tx, rx) = mpsc::unbounded_channel();
            *mock.calls.lock().expect("lock") = Some(tx);
            let app = Router::new().fallback(self::mock).with_state(mock.clone());
            let server = TestServer::serve(app, IngressPolicy::default()).await;
            let client = outbound::client().expect("outbound client");
            state.hosted = Hosted::new(client, &format!("http://{}", server.addr()))
                .expect("loopback mock origin");
            Some((server, mock, rx))
        } else {
            None
        };
        state.hosted.start(state.clone());
        let engine = TestServer::serve(http::router(state), IngressPolicy::default()).await;
        let events = Events::new(pool.clone());
        Self {
            auth: Auth::new(pool.clone()),
            chat: Chat::new(pool.clone(), events, unused_ai(), Hub::default())
                .with_approval_mode(ApprovalMode::Manual),
            db,
            pool,
            engine,
            service,
        }
    }

    fn addr(&self) -> SocketAddr {
        self.engine.addr()
    }

    async fn pair(&self, kind: Kind) -> (i64, String) {
        let token = self.auth.issue(kind).await.expect("issue a pairing token");
        let paired = self
            .auth
            .redeem(&token, kind, IpAddr::V4(Ipv4Addr::LOCALHOST))
            .await
            .expect("redeem the pairing token");
        (paired.id, paired.key.clone())
    }

    /// Requests a risky action from `device`, leaving a pending approval.
    async fn request_approval(&self, device: i64) {
        self.chat.bootstrap(device).await.expect("bootstrap");
        let bot = self.chat.list(device).await.expect("list bots").remove(0);
        let sent = self
            .chat
            .send(device, bot.session_id, RISKY, None, &Channels::default())
            .await;
        assert_eq!(sent, Ok(None), "the action waits for approval");
    }

    async fn status(&self, key: &str) -> RawResponse {
        support::request(self.addr(), "GET", "/api/hosted", &[&bearer(key)]).await
    }

    async fn post(&self, target: &str, key: &str, body: &str) -> RawResponse {
        support::request_with_body(self.addr(), "POST", target, &[JSON, &bearer(key)], body).await
    }

    async fn login(&self, key: &str, code: &str) -> RawResponse {
        self.post("/api/hosted/login", key, &format!(r#"{{"code":"{code}"}}"#))
            .await
    }

    async fn logout(&self, key: &str) -> RawResponse {
        self.post("/api/hosted/logout", key, "{}").await
    }

    /// The next request the mock service received.
    async fn next_call(&mut self) -> Call {
        let (_, _, calls) = self.service.as_mut().expect("configured");
        tokio::time::timeout(CALL_TIMEOUT, calls.recv())
            .await
            .expect("the service is called in time")
            .expect("mock is alive")
    }

    fn mock(&self) -> &Mock {
        &self.service.as_ref().expect("configured").1
    }

    async fn finish(self) {
        self.engine.stop().await;
        if let Some((server, ..)) = self.service {
            server.stop().await;
        }
        self.pool.close().await;
        self.db.drop_database().await;
    }
}

/// An AI runtime whose profile root is never written.
fn unused_ai() -> Ai {
    Ai::new(std::env::temp_dir().join("croffle-ai-unused"))
}

fn bearer(key: &str) -> String {
    format!("Authorization: Bearer {key}")
}

fn call(path: &str, bearer: Option<&str>, body: &str) -> Call {
    Call {
        path: path.to_owned(),
        bearer: bearer.map(str::to_owned),
        body: body.to_owned(),
    }
}

const ALERT: &str = r#"{"kind":"approval_requested"}"#;
const LOGGED_IN: &str = r#"{"configured":true,"logged_in":true}"#;
const LOGGED_OUT: &str = r#"{"configured":true,"logged_in":false}"#;

#[tokio::test]
async fn routes_need_an_active_device_and_strict_bodies() {
    let fx = Fixture::start(false).await;
    let addr = fx.addr();
    let unauthorized = r#"{"error":"unauthorized"}"#;
    let forbidden = r#"{"error":"forbidden"}"#;
    let invalid = r#"{"error":"invalid"}"#;
    let (_, device) = fx.pair(Kind::Device).await;
    let (_, node) = fx.pair(Kind::Node).await;
    let (revoked_id, revoked) = fx.pair(Kind::Device).await;
    fx.auth.revoke(revoked_id).await.expect("revoke");

    support::get(addr, "/api/hosted")
        .await
        .assert_json(401, unauthorized);
    for target in ["/api/hosted/login", "/api/hosted/logout"] {
        support::request_with_body(addr, "POST", target, &[JSON], "{}")
            .await
            .assert_json(401, unauthorized);
    }
    for key in [&revoked, &"0".repeat(64)] {
        fx.status(key).await.assert_json(401, unauthorized);
        fx.login(key, "one-use-code-1")
            .await
            .assert_json(401, unauthorized);
        fx.logout(key).await.assert_json(401, unauthorized);
    }
    fx.status(&node).await.assert_json(403, forbidden);
    fx.login(&node, "one-use-code-1")
        .await
        .assert_json(403, forbidden);
    fx.logout(&node).await.assert_json(403, forbidden);

    // Unconfigured: the status says so, login is unavailable, logout is a
    // harmless no-op.
    let unconfigured = r#"{"configured":false,"logged_in":false}"#;
    fx.status(&device).await.assert_json(200, unconfigured);
    fx.login(&device, "one-use-code-1")
        .await
        .assert_json(503, r#"{"error":"unavailable"}"#);
    fx.logout(&device).await.assert_json(200, unconfigured);

    for code in ["", "has space", "slash/code", "a".repeat(129).as_str()] {
        fx.login(&device, code).await.assert_json(400, invalid);
    }
    for body in [r#"{"code":"x","extra":1}"#, r#"{"code":1}"#, "[]", "{}"] {
        fx.post("/api/hosted/login", &device, body)
            .await
            .assert_json(400, invalid);
    }
    fx.post("/api/hosted/logout", &device, r#"{"all":true}"#)
        .await
        .assert_json(400, invalid);
    support::request_with_body(
        addr,
        "POST",
        "/api/hosted/logout",
        &["Content-Type: text/plain", &bearer(&device)],
        "{}",
    )
    .await
    .assert_json(415, r#"{"error":"unsupported_media_type"}"#);
    fx.finish().await;
}

#[tokio::test]
async fn only_approvals_requested_while_logged_in_alert() {
    let mut fx = Fixture::start(true).await;
    let (a, key_a) = fx.pair(Kind::Device).await;
    let (b, key_b) = fx.pair(Kind::Device).await;
    fx.status(&key_a).await.assert_json(200, LOGGED_OUT);

    // Requested before login: never alerts.
    fx.request_approval(a).await;

    fx.login(&key_a, "wrong-code")
        .await
        .assert_json(403, r#"{"error":"forbidden"}"#);
    assert_eq!(
        fx.next_call().await,
        call("/v1/engine/login", None, r#"{"code":"wrong-code"}"#)
    );
    fx.status(&key_a).await.assert_json(200, LOGGED_OUT);

    fx.login(&key_a, "one-use-code-1")
        .await
        .assert_json(200, LOGGED_IN);
    assert_eq!(
        fx.next_call().await,
        call("/v1/engine/login", None, r#"{"code":"one-use-code-1"}"#)
    );
    fx.status(&key_b).await.assert_json(200, LOGGED_IN);
    fx.login(&key_b, "one-use-code-2")
        .await
        .assert_json(409, r#"{"error":"conflict"}"#);

    // Requested after login, by any device: one fixed alert with the
    // session bearer and nothing else. Alerts go out in log order, so an
    // alert for the earlier request would have come first.
    fx.request_approval(b).await;
    let first = token(1);
    assert_eq!(
        fx.next_call().await,
        call("/v1/engine/push", Some(first.as_str()), ALERT)
    );

    // Logout ends pushing at once and tells the service once.
    fx.logout(&key_b).await.assert_json(200, LOGGED_OUT);
    assert_eq!(
        fx.next_call().await,
        call("/v1/engine/logout", Some(first.as_str()), "{}")
    );
    fx.status(&key_a).await.assert_json(200, LOGGED_OUT);
    fx.logout(&key_b).await.assert_json(200, LOGGED_OUT);

    // Requested while logged out: never alerts, not even after a new login.
    fx.request_approval(a).await;
    fx.login(&key_a, "one-use-code-1")
        .await
        .assert_json(403, r#"{"error":"forbidden"}"#);
    fx.next_call().await;
    fx.login(&key_b, "one-use-code-2")
        .await
        .assert_json(200, LOGGED_IN);
    fx.next_call().await;
    fx.request_approval(b).await;
    let second = token(2);
    assert_eq!(
        fx.next_call().await,
        call("/v1/engine/push", Some(second.as_str()), ALERT)
    );
    fx.logout(&key_a).await.assert_json(200, LOGGED_OUT);
    assert_eq!(
        fx.next_call().await,
        call("/v1/engine/logout", Some(second.as_str()), "{}")
    );
    fx.finish().await;
}

#[tokio::test]
async fn automatic_approvals_never_alert() {
    let mut fx = Fixture::start(true).await;
    let (a, key_a) = fx.pair(Kind::Device).await;
    fx.login(&key_a, "one-use-code-1")
        .await
        .assert_json(200, LOGGED_IN);
    fx.next_call().await;

    // The default mode releases the risky action at once: nobody is asked.
    let pool = fx.pool.clone();
    let auto = Chat::new(pool.clone(), Events::new(pool), unused_ai(), Hub::default());
    auto.bootstrap(a).await.expect("bootstrap");
    let bot = auto.list(a).await.expect("list bots").remove(0);
    let sent = auto
        .send(a, bot.session_id, RISKY, None, &Channels::default())
        .await;
    assert!(matches!(sent, Ok(Some(_))), "{sent:?}");

    // Alerts go out in log order, so an alert for the released action
    // would have come first.
    fx.request_approval(a).await;
    let first = token(1);
    assert_eq!(
        fx.next_call().await,
        call("/v1/engine/push", Some(first.as_str()), ALERT)
    );
    // Nothing else was pushed: the next call is the logout.
    fx.logout(&key_a).await.assert_json(200, LOGGED_OUT);
    assert_eq!(
        fx.next_call().await,
        call("/v1/engine/logout", Some(first.as_str()), "{}")
    );
    fx.finish().await;
}

#[tokio::test]
async fn revocation_or_a_rejected_session_logs_out() {
    let mut fx = Fixture::start(true).await;
    let (a, key_a) = fx.pair(Kind::Device).await;
    let (b, key_b) = fx.pair(Kind::Device).await;

    fx.login(&key_a, "one-use-code-1")
        .await
        .assert_json(200, LOGGED_IN);
    fx.next_call().await;
    // Revoking the device that logged in ends the session before any
    // further alert, and the service is told once.
    fx.auth.revoke(a).await.expect("revoke");
    fx.request_approval(b).await;
    fx.status(&key_b).await.assert_json(200, LOGGED_OUT);
    assert_eq!(
        fx.next_call().await,
        call("/v1/engine/logout", Some(token(1).as_str()), "{}")
    );

    // A session the service rejects ends at the first refused alert.
    fx.login(&key_b, "one-use-code-2")
        .await
        .assert_json(200, LOGGED_IN);
    fx.next_call().await;
    fx.mock().reject_push.store(true, Ordering::SeqCst);
    fx.request_approval(b).await;
    assert_eq!(
        fx.next_call().await,
        call("/v1/engine/push", Some(token(2).as_str()), ALERT)
    );
    let deadline = tokio::time::Instant::now() + CALL_TIMEOUT;
    while fx.status(&key_b).await.body != LOGGED_OUT {
        assert!(tokio::time::Instant::now() < deadline, "session ended");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    fx.finish().await;
}
