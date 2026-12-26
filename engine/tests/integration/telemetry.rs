//! Telemetry over real TCP with a loopback mock collector: nothing before
//! the first answer, immediate opt-out for every client, the allowlisted
//! report document, authentication, failures without retry, and the
//! engine-wide rate limit. The choice lives in the settings registry, and
//! every stored answer reaches every device as a `settings_changed` event
//! that names the key only.

use std::ffi::OsString;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use croffle_engine::Fault;
use croffle_engine::auth::{Auth, Kind};
use croffle_engine::events::Events;
use croffle_engine::http::{AppState, router};
use croffle_engine::ingress::IngressPolicy;
use croffle_engine::socket::PROTOCOL;
use croffle_engine::telemetry::{MAX_REPORTS_PER_MINUTE, REPORT_URL, Telemetry};
use croffle_engine::{db, outbound};
use croffle_proto::v1::envelope::Payload;
use croffle_proto::v1::{self, Envelope};
use croffle_proto::{decode_envelope, encode_envelope};
use futures_util::future::join_all;
use futures_util::{SinkExt, StreamExt};
use sqlx::PgPool;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::http::header::SEC_WEBSOCKET_PROTOCOL;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

use crate::support::{RawResponse, TestDb, TestServer, request, request_with_body};

const JSON: &str = "Content-Type: application/json";
const OPEN: &str = r#"{"kind":"app_open"}"#;
const CRASH: &str = r#"{"kind":"app_crash"}"#;
const UNASKED: &str = r#"{"enabled":true,"asked":false,"configured":true}"#;
const ON: &str = r#"{"enabled":true,"asked":true,"configured":true}"#;
const OFF: &str = r#"{"enabled":false,"asked":true,"configured":true}"#;
const SENT: &str = r#"{"sent":true}"#;
const DROPPED: &str = r#"{"sent":false}"#;
/// Longest wait for one WebSocket frame.
const WAIT: Duration = Duration::from_secs(15);

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

#[derive(Clone)]
struct Received {
    reports: Arc<Mutex<Vec<(HeaderMap, Bytes)>>>,
    calls: Arc<AtomicU32>,
    status: StatusCode,
}

async fn collect(State(received): State<Received>, headers: HeaderMap, body: Bytes) -> Response {
    received.calls.fetch_add(1, Ordering::SeqCst);
    received
        .reports
        .lock()
        .expect("collector lock")
        .push((headers, body));
    if received.status.is_redirection() {
        return (
            received.status,
            [(header::LOCATION, "http://127.0.0.1:9/elsewhere")],
        )
            .into_response();
    }
    received.status.into_response()
}

/// A loopback collector answering every report with `status`.
struct Collector {
    server: TestServer,
    received: Received,
}

impl Collector {
    async fn start(status: StatusCode) -> Self {
        let received = Received {
            reports: Arc::default(),
            calls: Arc::default(),
            status,
        };
        let app = Router::new()
            .route("/report", post(collect))
            .with_state(received.clone());
        let server = TestServer::serve(app, IngressPolicy::default()).await;
        Self { server, received }
    }

    fn url(&self) -> String {
        format!("http://{}/report", self.server.addr())
    }

    fn calls(&self) -> u32 {
        self.received.calls.load(Ordering::SeqCst)
    }

    fn bodies(&self) -> Vec<String> {
        self.received
            .reports
            .lock()
            .expect("collector lock")
            .iter()
            .map(|(_, body)| String::from_utf8(body.to_vec()).expect("UTF-8 report"))
            .collect()
    }

    fn headers(&self) -> Vec<HeaderMap> {
        self.received
            .reports
            .lock()
            .expect("collector lock")
            .iter()
            .map(|(headers, _)| headers.clone())
            .collect()
    }

    async fn stop(self) {
        self.server.stop().await;
    }
}

/// A migrated engine reporting to `url`, or to nothing.
struct Engine {
    db: TestDb,
    pool: PgPool,
    server: TestServer,
}

impl Engine {
    async fn start(url: Option<&str>) -> Self {
        let db = TestDb::create().await;
        let pool = db.pool().await;
        db::migrate(&pool).await.expect("migrate test database");
        let server = serve(&pool, url).await;
        Self { db, pool, server }
    }

    fn addr(&self) -> SocketAddr {
        self.server.addr()
    }

    async fn pair(&self, kind: Kind) -> (i64, String) {
        let auth = Auth::new(self.pool.clone());
        let token = auth.issue(kind).await.expect("issue a pairing token");
        let credentials = auth
            .redeem(&token, kind, IpAddr::from([127, 0, 0, 1]))
            .await
            .expect("redeem the pairing token");
        (credentials.id, credentials.key)
    }

    async fn finish(self) {
        self.server.stop().await;
        self.pool.close().await;
        self.db.drop_database().await;
    }
}

async fn serve(pool: &PgPool, url: Option<&str>) -> TestServer {
    let mut state = AppState::new(pool.clone());
    if let Some(url) = url {
        let client = outbound::client().expect("outbound client");
        state.telemetry = Telemetry::new(client, url).expect("valid mock collector URL");
    }
    TestServer::serve(router(state), IngressPolicy::default()).await
}

#[test]
fn the_production_setting_takes_https_collectors_only() {
    use std::os::unix::ffi::OsStringExt;

    let configured = |value: Option<OsString>| {
        let client = outbound::client().expect("outbound client");
        Telemetry::from_lookup(client, |name| {
            assert_eq!(name, REPORT_URL);
            value.clone()
        })
        .err()
    };
    assert_eq!(configured(None), None, "unset sends nothing");
    assert_eq!(
        configured(Some(OsString::new())),
        None,
        "empty sends nothing"
    );
    assert_eq!(
        configured(Some("https://reports.example.com/report".into())),
        None
    );
    for rejected in [
        "http://127.0.0.1:9000/report",
        "http://[::1]:9000/report",
        "http://reports.example.com/report",
        "https://user:pass@reports.example.com/report",
    ] {
        assert_eq!(
            configured(Some(rejected.into())),
            Some(Fault::Invalid),
            "{rejected}"
        );
    }
    assert_eq!(
        configured(Some(OsString::from_vec(
            b"https://\xff.example.com/".to_vec()
        ))),
        Some(Fault::Invalid)
    );
}

fn bearer(key: &str) -> String {
    format!("Authorization: Bearer {key}")
}

async fn status(addr: SocketAddr, key: &str) -> RawResponse {
    request(addr, "GET", "/api/telemetry", &[&bearer(key)]).await
}

async fn answer(addr: SocketAddr, key: &str, enabled: bool) -> RawResponse {
    let body = format!(r#"{{"enabled":{enabled}}}"#);
    request_with_body(addr, "POST", "/api/telemetry", &[JSON, &bearer(key)], &body).await
}

async fn report(addr: SocketAddr, key: &str, body: &str) -> RawResponse {
    request_with_body(
        addr,
        "POST",
        "/api/telemetry/report",
        &[JSON, &bearer(key)],
        body,
    )
    .await
}

fn expected(kind: &str) -> String {
    format!(
        r#"{{"kind":"{kind}","version":"{}"}}"#,
        env!("CARGO_PKG_VERSION")
    )
}

/// The event every stored answer of device `actor` appends.
fn changed(actor: i64) -> v1::Event {
    v1::Event {
        cursor: 0,
        kind: "settings_changed".to_owned(),
        bot_id: 0,
        session_id: 0,
        text: "telemetry".to_owned(),
        approval_id: 0,
        actor_id: actor,
        created_at_ms: 0,
        image_count: 0,
    }
}

/// `event` with its cursor and stored time cleared for comparison, after
/// checking that it has a time.
fn comparable(event: v1::Event) -> v1::Event {
    assert!(event.created_at_ms > 0, "{event:?}");
    v1::Event {
        cursor: 0,
        created_at_ms: 0,
        ..event
    }
}

/// Every event in the log, with cursors and times cleared for comparison.
async fn logged(pool: &PgPool) -> Vec<v1::Event> {
    let events = Events::new(pool.clone());
    let mut all = Vec::new();
    loop {
        let page = events
            .page(all.last().map_or(0, |event: &v1::Event| event.cursor))
            .await
            .expect("read the event log");
        if page.is_empty() {
            return all.into_iter().map(comparable).collect();
        }
        all.extend(page);
    }
}

/// The stored choice as JSON text and the device that wrote it.
async fn stored(pool: &PgPool) -> Option<(String, Option<i64>)> {
    sqlx::query_as("SELECT value::text, updated_by FROM croffle.settings WHERE key = 'telemetry'")
        .fetch_optional(pool)
        .await
        .expect("read the telemetry setting")
}

/// A live `/ws` session of device `key` after its replay.
async fn watch(addr: SocketAddr, key: &str) -> Ws {
    let mut request = format!("ws://{addr}/ws")
        .into_client_request()
        .expect("valid client request");
    request
        .headers_mut()
        .insert(SEC_WEBSOCKET_PROTOCOL, HeaderValue::from_static(PROTOCOL));
    let (mut ws, _) = connect_async(request).await.expect("upgrade accepted");
    let authenticate = Envelope {
        payload: Some(Payload::Authenticate(v1::Authenticate {
            key: key.to_owned(),
            cursor: 0,
        })),
    };
    ws.send(Message::Binary(
        encode_envelope(&authenticate)
            .expect("valid envelope")
            .into(),
    ))
    .await
    .expect("send the key");
    loop {
        match next(&mut ws).await {
            Payload::Event(_) => {}
            Payload::Ready(_) => return ws,
            other => panic!("unexpected frame during replay: {other:?}"),
        }
    }
}

async fn next(ws: &mut Ws) -> Payload {
    loop {
        let message = tokio::time::timeout(WAIT, ws.next())
            .await
            .expect("frame arrives in time")
            .expect("connection open")
            .expect("readable frame");
        match message {
            Message::Binary(bytes) => {
                return decode_envelope(&bytes)
                    .expect("engine sends valid envelopes")
                    .payload
                    .expect("payload set");
            }
            Message::Ping(_) | Message::Pong(_) => {}
            other => panic!("expected a binary frame, got {other:?}"),
        }
    }
}

/// The next live event, with its cursor and time cleared.
async fn next_event(ws: &mut Ws) -> v1::Event {
    match next(ws).await {
        Payload::Event(event) => comparable(event),
        other => panic!("expected an event, got {other:?}"),
    }
}

#[tokio::test]
async fn reports_wait_for_the_answer_and_stop_at_once_on_opt_out() {
    let collector = Collector::start(StatusCode::NO_CONTENT).await;
    let url = collector.url();
    let engine = Engine::start(Some(&url)).await;
    let (first_id, first) = engine.pair(Kind::Device).await;
    // A second app that never refreshes its view of the choice.
    let (stale_id, stale) = engine.pair(Kind::Device).await;

    status(engine.addr(), &first)
        .await
        .assert_json(200, UNASKED);
    for body in [OPEN, CRASH] {
        report(engine.addr(), &stale, body)
            .await
            .assert_json(200, DROPPED);
    }
    assert_eq!(collector.calls(), 0, "nothing before the first answer");

    answer(engine.addr(), &first, true)
        .await
        .assert_json(200, ON);
    report(engine.addr(), &stale, OPEN)
        .await
        .assert_json(200, SENT);
    report(engine.addr(), &stale, CRASH)
        .await
        .assert_json(200, SENT);
    assert_eq!(
        collector.bodies(),
        [expected("app_open"), expected("app_crash")]
    );

    answer(engine.addr(), &first, false)
        .await
        .assert_json(200, OFF);
    for body in [OPEN, CRASH] {
        report(engine.addr(), &stale, body)
            .await
            .assert_json(200, DROPPED);
    }
    assert_eq!(collector.calls(), 2, "the opt-out binds every device");
    status(engine.addr(), &stale).await.assert_json(200, OFF);

    // The choice survives an engine restart.
    engine.server.stop().await;
    let restarted = serve(&engine.pool, Some(&url)).await;
    status(restarted.addr(), &stale).await.assert_json(200, OFF);
    report(restarted.addr(), &stale, OPEN)
        .await
        .assert_json(200, DROPPED);
    assert_eq!(collector.calls(), 2);

    // The choice can change later.
    answer(restarted.addr(), &stale, true)
        .await
        .assert_json(200, ON);
    report(restarted.addr(), &first, OPEN)
        .await
        .assert_json(200, SENT);
    assert_eq!(collector.calls(), 3);
    assert_eq!(
        logged(&engine.pool).await,
        [changed(first_id), changed(first_id), changed(stale_id)]
    );
    assert_eq!(
        stored(&engine.pool).await,
        Some(("true".to_owned(), Some(stale_id)))
    );

    restarted.stop().await;
    engine.pool.close().await;
    engine.db.drop_database().await;
    collector.stop().await;
}

#[tokio::test]
async fn a_stale_first_answer_cannot_undo_another_devices_choice() {
    let collector = Collector::start(StatusCode::OK).await;
    let engine = Engine::start(Some(&collector.url())).await;
    let (first_id, first) = engine.pair(Kind::Device).await;
    let (late_id, late) = engine.pair(Kind::Device).await;
    let initial = |enabled: bool| format!(r#"{{"enabled":{enabled},"first":true}}"#);
    let addr = engine.addr();
    let post = |key: &str, body: String| {
        let auth = bearer(key);
        async move { request_with_body(addr, "POST", "/api/telemetry", &[JSON, &auth], &body).await }
    };

    post(&first, initial(false)).await.assert_json(200, OFF);
    // The other device still shows the question and answers it later.
    post(&late, initial(true)).await.assert_json(200, OFF);
    report(engine.addr(), &late, OPEN)
        .await
        .assert_json(200, DROPPED);
    // A deliberate settings change still applies.
    post(&late, r#"{"enabled":true,"first":false}"#.to_owned())
        .await
        .assert_json(200, ON);
    post(&first, initial(false)).await.assert_json(200, ON);
    post(&first, r#"{"enabled":true,"first":"yes"}"#.to_owned())
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);
    assert_eq!(collector.calls(), 0);
    // Ignored first answers and rejected bodies change nothing visible.
    assert_eq!(
        logged(&engine.pool).await,
        [changed(first_id), changed(late_id)]
    );
    assert_eq!(
        stored(&engine.pool).await,
        Some(("true".to_owned(), Some(late_id)))
    );

    engine.finish().await;
    collector.stop().await;
}

#[tokio::test]
async fn concurrent_first_answers_store_exactly_one() {
    let engine = Engine::start(None).await;
    let mut devices = Vec::new();
    for _ in 0..8 {
        devices.push(engine.pair(Kind::Device).await);
    }
    let addr = engine.addr();
    let answers =
        join_all(
            devices.iter().enumerate().map(|(index, (_, key))| {
                let auth = bearer(key);
                let body = format!(r#"{{"enabled":{},"first":true}}"#, index % 2 == 0);
                async move {
                    request_with_body(addr, "POST", "/api/telemetry", &[JSON, &auth], &body).await
                }
            }),
        )
        .await;

    let (value, winner) = stored(&engine.pool).await.expect("one answer stored");
    let winner = winner.expect("the answering device is recorded");
    let index = devices
        .iter()
        .position(|(id, _)| *id == winner)
        .expect("a racing device won");
    assert_eq!(value, (index % 2 == 0).to_string());
    let choice = format!(r#"{{"enabled":{value},"asked":true,"configured":false}}"#);
    for answered in &answers {
        answered.assert_json(200, &choice);
    }
    assert_eq!(logged(&engine.pool).await, [changed(winner)]);

    engine.finish().await;
}

#[tokio::test]
async fn every_device_sees_an_answer_live_without_its_value() {
    let engine = Engine::start(None).await;
    let (answering_id, answering) = engine.pair(Kind::Device).await;
    let (watching_id, watching) = engine.pair(Kind::Device).await;
    // Connecting also creates the default bot and its session.
    let mut ws = watch(engine.addr(), &watching).await;

    answer(engine.addr(), &answering, false)
        .await
        .assert_json(200, r#"{"enabled":false,"asked":true,"configured":false}"#);
    assert_eq!(next_event(&mut ws).await, changed(answering_id));
    answer(engine.addr(), &answering, true)
        .await
        .assert_json(200, r#"{"enabled":true,"asked":true,"configured":false}"#);
    assert_eq!(next_event(&mut ws).await, changed(answering_id));

    // Besides the connection's bootstrap, the log holds exactly one event per
    // answer, naming the key only; the setting holds only the boolean, and
    // no device key reaches either table.
    let bootstrap = |kind: &str, session_id: i64, text: &str| v1::Event {
        cursor: 0,
        kind: kind.to_owned(),
        bot_id: 1,
        session_id,
        text: text.to_owned(),
        approval_id: 0,
        actor_id: watching_id,
        created_at_ms: 0,
        image_count: 0,
    };
    assert_eq!(
        logged(&engine.pool).await,
        [
            bootstrap("bot", 0, "croffle"),
            bootstrap("session", 1, ""),
            changed(answering_id),
            changed(answering_id),
        ]
    );
    assert_eq!(
        stored(&engine.pool).await,
        Some(("true".to_owned(), Some(answering_id)))
    );
    let texts: Vec<String> = sqlx::query_scalar(
        "SELECT text FROM croffle.events UNION ALL SELECT value::text FROM croffle.settings",
    )
    .fetch_all(&engine.pool)
    .await
    .expect("read events and settings");
    for text in &texts {
        assert!(
            !text.contains(&answering) && !text.contains(&watching),
            "device key leaked: {text}"
        );
    }

    ws.close(None).await.expect("close handshake");
    engine.finish().await;
}

#[tokio::test]
async fn only_the_allowlisted_document_leaves_the_engine() {
    let collector = Collector::start(StatusCode::OK).await;
    let engine = Engine::start(Some(&collector.url())).await;
    let (key_id, key) = engine.pair(Kind::Device).await;
    answer(engine.addr(), &key, true).await.assert_json(200, ON);

    for body in [
        r#"{"kind":"app_crash","message":"secret-detail"}"#,
        r#"{"kind":"app_crash","stack":"at secret-detail"}"#,
        r#"{"kind":"app_open","version":"9.9.9"}"#,
        r#"{"kind":"other"}"#,
        r#"{"kind":"APP_OPEN"}"#,
        r#"{"kind":null}"#,
        r#"{}"#,
        r#"[{"kind":"app_open"}]"#,
        r#"{"kind":"app_open","kind":"app_crash"}"#,
        r#"{"kind":"app_open"} trailing"#,
    ] {
        report(engine.addr(), &key, body)
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
    }
    let plain = request_with_body(
        engine.addr(),
        "POST",
        "/api/telemetry/report",
        &["Content-Type: text/plain", &bearer(&key)],
        OPEN,
    )
    .await;
    assert_eq!(plain.status, 415, "{plain:?}");
    for body in [
        r#"{"enabled":true,"asked":false}"#,
        r#"{"enabled":"yes"}"#,
        r#"{}"#,
    ] {
        request_with_body(
            engine.addr(),
            "POST",
            "/api/telemetry",
            &[JSON, &bearer(&key)],
            body,
        )
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);
    }
    assert_eq!(collector.calls(), 0);

    let sent = request_with_body(
        engine.addr(),
        "POST",
        "/api/telemetry/report",
        &[
            JSON,
            &bearer(&key),
            "User-Agent: secret-agent",
            "Cookie: session=secret-detail",
            "Accept-Language: secret-detail",
        ],
        CRASH,
    )
    .await;
    sent.assert_json(200, SENT);
    assert_eq!(collector.bodies(), [expected("app_crash")]);
    let headers = &collector.headers()[0];
    assert_eq!(headers[header::CONTENT_TYPE], "application/json");
    for name in [
        header::AUTHORIZATION,
        header::COOKIE,
        header::USER_AGENT,
        header::ACCEPT_LANGUAGE,
        header::ORIGIN,
        header::FORWARDED,
    ] {
        assert!(!headers.contains_key(&name), "{name} leaked: {headers:?}");
    }
    assert!(
        headers
            .values()
            .all(|value| !value.as_bytes().windows(6).any(|w| w == b"secret")),
        "{headers:?}"
    );
    // Rejected bodies stored nothing; reports never touch the settings.
    assert_eq!(logged(&engine.pool).await, [changed(key_id)]);
    assert_eq!(
        stored(&engine.pool).await,
        Some(("true".to_owned(), Some(key_id)))
    );

    engine.finish().await;
    collector.stop().await;
}

#[tokio::test]
async fn routes_need_an_active_device() {
    let collector = Collector::start(StatusCode::OK).await;
    let engine = Engine::start(Some(&collector.url())).await;
    let (_, node) = engine.pair(Kind::Node).await;
    let (revoked_id, revoked) = engine.pair(Kind::Device).await;
    let (_, key) = engine.pair(Kind::Device).await;
    Auth::new(engine.pool.clone())
        .revoke(revoked_id)
        .await
        .expect("revoke a device");

    let unknown = "0".repeat(64);
    for (credential, code) in [
        (None, 401),
        (Some(unknown.as_str()), 401),
        (Some(revoked.as_str()), 401),
        (Some(node.as_str()), 403),
    ] {
        let headers: Vec<String> = credential.map(bearer).into_iter().collect();
        let mut with_json: Vec<&str> = headers.iter().map(String::as_str).collect();
        let only_auth = with_json.clone();
        with_json.push(JSON);
        let body = |code: u16| match code {
            401 => r#"{"error":"unauthorized"}"#,
            _ => r#"{"error":"forbidden"}"#,
        };
        request(engine.addr(), "GET", "/api/telemetry", &only_auth)
            .await
            .assert_json(code, body(code));
        request_with_body(
            engine.addr(),
            "POST",
            "/api/telemetry",
            &with_json,
            r#"{"enabled":true}"#,
        )
        .await
        .assert_json(code, body(code));
        request_with_body(
            engine.addr(),
            "POST",
            "/api/telemetry/report",
            &with_json,
            OPEN,
        )
        .await
        .assert_json(code, body(code));
    }
    let queried = request(
        engine.addr(),
        "GET",
        "/api/telemetry?key=x",
        &[&bearer(&key)],
    )
    .await;
    assert_eq!(queried.status, 400, "{queried:?}");

    status(engine.addr(), &key).await.assert_json(200, UNASKED);
    assert_eq!(collector.calls(), 0);
    // Refused writers leave neither a setting nor an event behind.
    assert!(logged(&engine.pool).await.is_empty());
    assert_eq!(stored(&engine.pool).await, None);

    engine.finish().await;
    collector.stop().await;
}

#[tokio::test]
async fn an_unconfigured_engine_never_transmits() {
    let engine = Engine::start(None).await;
    let (_, key) = engine.pair(Kind::Device).await;
    status(engine.addr(), &key)
        .await
        .assert_json(200, r#"{"enabled":true,"asked":false,"configured":false}"#);
    answer(engine.addr(), &key, true)
        .await
        .assert_json(200, r#"{"enabled":true,"asked":true,"configured":false}"#);
    for body in [OPEN, CRASH] {
        report(engine.addr(), &key, body)
            .await
            .assert_json(200, DROPPED);
    }
    engine.finish().await;
}

#[tokio::test]
async fn collector_failures_are_unavailable_and_never_retried() {
    for status in [StatusCode::INTERNAL_SERVER_ERROR, StatusCode::FOUND] {
        let collector = Collector::start(status).await;
        let engine = Engine::start(Some(&collector.url())).await;
        let (_, key) = engine.pair(Kind::Device).await;
        answer(engine.addr(), &key, true).await.assert_json(200, ON);
        report(engine.addr(), &key, CRASH)
            .await
            .assert_json(503, r#"{"error":"unavailable"}"#);
        assert_eq!(collector.calls(), 1, "{status}: one attempt, no retry");
        engine.finish().await;
        collector.stop().await;
    }

    let gone = Collector::start(StatusCode::OK).await;
    let url = gone.url();
    gone.stop().await;
    let engine = Engine::start(Some(&url)).await;
    let (_, key) = engine.pair(Kind::Device).await;
    answer(engine.addr(), &key, true).await.assert_json(200, ON);
    report(engine.addr(), &key, OPEN)
        .await
        .assert_json(503, r#"{"error":"unavailable"}"#);
    engine.finish().await;
}

#[tokio::test]
async fn reports_are_rate_limited_engine_wide() {
    let collector = Collector::start(StatusCode::OK).await;
    let engine = Engine::start(Some(&collector.url())).await;
    let (_, first) = engine.pair(Kind::Device).await;
    let (_, second) = engine.pair(Kind::Device).await;
    answer(engine.addr(), &first, true)
        .await
        .assert_json(200, ON);
    for index in 0..MAX_REPORTS_PER_MINUTE {
        let key = if index % 2 == 0 { &first } else { &second };
        report(engine.addr(), key, OPEN)
            .await
            .assert_json(200, SENT);
    }
    report(engine.addr(), &second, CRASH)
        .await
        .assert_json(429, r#"{"error":"limited"}"#);
    assert_eq!(collector.calls(), MAX_REPORTS_PER_MINUTE);
    engine.finish().await;
    collector.stop().await;
}
