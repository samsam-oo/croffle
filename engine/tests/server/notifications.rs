//! Web Push registration and Apple notifications through a loopback mock gateway:
//! the device boundary
//! of `/api/notifications`, sealed send tokens bound to their device and
//! gateway, one notification for each finished reply and each question
//! to the user a device does not have yet, and retries that end with the
//! reason for them.
//!
//! Tokens are sealed under the engine's keys, which are set up once per
//! process from its AI home, so the tests that store one run themselves again
//! as a child process with a home of its own ([`isolated`]).

use std::collections::VecDeque;
use std::net::{IpAddr, Ipv4Addr};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::support::log::Client as Ws;
use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::routing::post;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use croffle_engine::ai::{self, Ai};
use croffle_engine::auth::{Auth, Kind};
use croffle_engine::chat::Chat;
use croffle_engine::db::PgPool;
use croffle_engine::http::{self, AppState};
use croffle_engine::ingress::{IngressPolicy, PROXY_KEY};
use croffle_engine::nodes::Hub;
use croffle_engine::notifications::{GATEWAY_URL, Notifications, Timing, WEB_PUSH_SUBJECT};
use croffle_engine::people;
use croffle_engine::{db, outbound, secrets};
use croffle_proto::v1;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::support::{self, RawResponse, TestDb, TestServer};

const ROUTE: &str = "/api/notifications";
const ALERTS: &str = "/api/inbox/alerts";
const WEB_ROUTE: &str = "/api/notifications/web";
const BINDING: &str = "/api/notifications/binding";
const PREVIEW: &str = "/api/notifications/preview";
const TEST: &str = "/api/notifications/test";
const PREVIEW_KEY: [u8; 32] = [0xbe; 32];
const PRIVATE_REPLY: &str = "A private answer";
const WEB_ENDPOINT: &str = "https://fcm.googleapis.com/fcm/send/croffle-test-endpoint";
const WEB_AUTH: &str = "AQIDBAUGBwgJCgsMDQ4PEA";
const JSON: &str = "Content-Type: application/json";
/// The last migration that keeps send tokens of 64 hex digits.
const EARLIER_TOKENS: i64 = 70;
/// Set only for the child process.
const CHILD: &str = "CROFFLE_TEST_NOTIFICATIONS";
/// Longest run of the child process.
const CHILD_WAIT: Duration = Duration::from_secs(120);
/// The engine's waits, shortened. The retry leaves a test time to reconnect,
/// replace, or revoke a device before it.
const TIMING: Timing = Timing {
    poll: Duration::from_millis(50),
    grace: Duration::from_millis(500),
    retries: [Duration::from_secs(1); 3],
    leave: Duration::from_secs(1),
    trial_every: Duration::from_secs(60),
};
/// Longest wait for anything that must happen, on a busy machine too.
const CALL_WAIT: Duration = Duration::from_secs(20);
/// Longer than the poll and grace of a notification that must not come.
const QUIET: Duration = Duration::from_secs(1);
/// Longer than the poll, grace, and first retry of one that must not come.
const NO_RETRY: Duration = Duration::from_secs(2);

/// One notification the gateway received.
#[derive(Debug, PartialEq, Eq)]
struct Call {
    kind: String,
    token: String,
    id: String,
    sealed: Option<String>,
}

impl Call {
    /// Open exactly the APNs envelope an app receives, with no engine state.
    fn decrypt(&self, key: &[u8; 32]) -> Value {
        let sealed = self.sealed.as_ref().expect("encrypted click target");
        assert_eq!(sealed.len(), 2089);
        let mut wire = URL_SAFE_NO_PAD
            .decode(sealed.strip_prefix("v1.").expect("version"))
            .expect("base64url");
        let (nonce, body) = wire.split_at_mut(12);
        let nonce = Nonce::try_assume_unique_for_key(nonce).expect("nonce");
        let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key).expect("key"));
        let aad = format!("croffle.notification.v1:{}:{}", self.kind, self.id);
        let plain = key
            .open_in_place(nonce, Aad::from(aad.as_bytes()), body)
            .expect("authenticate kind, id and ciphertext");
        assert_eq!(plain.len(), 1536);
        assert_eq!(plain.last(), Some(&b' '));
        serde_json::from_slice(plain).expect("padded alert JSON")
    }
}

#[derive(Clone)]
struct Gateway {
    calls: mpsc::UnboundedSender<Call>,
    /// Answers of the next calls; `204` once there are none.
    answers: Arc<Mutex<VecDeque<StatusCode>>>,
}

/// Obviously fake send tokens in the gateway's format, as short as allowed.
fn token(digit: char) -> String {
    format!("s1.{}", digit.to_string().repeat(64))
}

/// The longest send token, with every kind of character it may have.
fn longest() -> String {
    format!("s1.{}Z9-_", "a".repeat(6140))
}

/// The stored card, titled "Trip", of one question of type `kind`.
fn card(kind: &str, title: &str) -> Value {
    let mut question = json!({"id":"q", "type":kind, "title":title, "required":true});
    if kind == "single_select" {
        question["options"] = json!([{"id":"a","label":"Alpha"}, {"id":"b","label":"Beta"}]);
    }
    json!({"title":"Trip", "presentation":"form", "questions":[question], "timeout_seconds":900})
}

/// A question's request ID in the engine's format.
fn question_id(digit: char) -> String {
    digit.to_string().repeat(32)
}

async fn receive(State(gateway): State<Gateway>, headers: HeaderMap, body: Bytes) -> StatusCode {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .expect("a bearer token")
        .to_owned();
    let body: Value = serde_json::from_slice(&body).expect("JSON body");
    let kind = body["kind"].as_str().expect("a kind").to_owned();
    let id = body["id"].as_str().expect("an ID").to_owned();
    let sealed = body
        .get("sealed")
        .map(|value| value.as_str().expect("ciphertext").to_owned());
    let mut expected = json!({ "kind": kind, "id": id });
    if let Some(sealed) = &sealed {
        expected["sealed"] = json!(sealed);
    }
    assert_eq!(body, expected, "nothing else is sent");
    assert!(
        id.len() == 64 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
        "{id}"
    );
    // Taken first: once the test sees the call, it may add the next answer.
    let answer = gateway.answers.lock().expect("lock").pop_front();
    // Fails only once the test stopped listening, while shutting down.
    gateway
        .calls
        .send(Call {
            kind,
            token,
            id,
            sealed,
        })
        .ok();
    answer.unwrap_or(StatusCode::NO_CONTENT)
}

struct Device {
    id: i64,
    key: String,
}

struct Engine {
    db: TestDb,
    pool: PgPool,
    state: AppState,
    engine: TestServer,
    gateway: TestServer,
    origin: String,
    answers: Arc<Mutex<VecDeque<StatusCode>>>,
    calls: mpsc::UnboundedReceiver<Call>,
}

impl Engine {
    /// An engine with a mock gateway that does not send anything before
    /// [`Engine::watch`].
    async fn start() -> Self {
        let db = TestDb::migrated().await;
        let pool = db.pool().await;
        Self::start_with(db, pool, TIMING).await
    }

    async fn start_with(db: TestDb, pool: PgPool, timing: Timing) -> Self {
        secrets::initialize(&pool).await.expect("engine keys");
        let (sender, calls) = mpsc::unbounded_channel();
        let answers = Arc::new(Mutex::default());
        let app = Router::new()
            .route("/v1/notifications/send", post(receive))
            .with_state(Gateway {
                calls: sender,
                answers: Arc::clone(&answers),
            });
        let gateway = TestServer::serve(app, IngressPolicy::default()).await;
        let origin = format!("http://{}", gateway.addr());
        let state = with_gateway(&pool, &origin, timing);
        let engine = TestServer::serve(http::router(state.clone()), IngressPolicy::default()).await;
        Self {
            db,
            pool,
            state,
            engine,
            gateway,
            origin,
            answers,
            calls,
        }
    }

    /// Starts sending notifications for replies from here on.
    async fn watch(&self) {
        let started = self.state.notifications.start(&self.state).await;
        started.expect("start notifications");
    }

    async fn get(&self, device: &Device) -> RawResponse {
        support::request(self.engine.addr(), "GET", ROUTE, &[&bearer(&device.key)]).await
    }

    async fn post(&self, device: &Device, body: &Value) -> RawResponse {
        self.post_to(device, ROUTE, body).await
    }

    async fn post_to(&self, device: &Device, route: &str, body: &Value) -> RawResponse {
        support::request_with_body(
            self.engine.addr(),
            "POST",
            route,
            &[JSON, &bearer(&device.key)],
            &body.to_string(),
        )
        .await
    }

    async fn binding(&self, device: &Device) -> String {
        let response =
            support::request(self.engine.addr(), "GET", BINDING, &[&bearer(&device.key)]).await;
        assert_eq!(response.status, 200);
        let value: Value = serde_json::from_str(&response.body).expect("binding");
        let binding = value["binding"].as_str().expect("click binding");
        assert!(
            binding.len() == 32
                && binding
                    .bytes()
                    .all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
        );
        assert_eq!(value, json!({"binding":binding}));
        binding.to_owned()
    }

    async fn preview(&self, device: &Device, cursor: i64) -> RawResponse {
        self.post_to(device, PREVIEW, &json!({"cursor":cursor.to_string()}))
            .await
    }

    /// Asks for a test push through the gateway.
    async fn trial(&self, device: &Device) -> RawResponse {
        self.post_to(device, TEST, &json!({"web":false})).await
    }

    async fn alerts(&self, device: &Device, change: Value) -> Value {
        live_alert(self.post_to(device, ALERTS, &change).await)
    }

    fn status(&self, enabled: bool) -> String {
        format!(
            r#"{{"gateway":"{}","enabled":{enabled},"test":true}}"#,
            self.origin
        )
    }

    /// A device opted into replies as well as important alerts.
    async fn register(&self, token: &str) -> Device {
        let device = pair(&self.pool, Kind::Device).await;
        self.alerts(&device, json!({"replies":true})).await;
        self.replace(&device, token).await;
        device
    }

    /// A phone, which shows alerts only when they are pushed to it.
    async fn phone(&self, token: &str) -> Device {
        let device = pair(&self.pool, Kind::Device).await;
        self.alerts(&device, json!({"replies":true})).await;
        self.post(
            &device,
            &json!({"send_token":token,"preview_key":hex::encode(PREVIEW_KEY),"push_only":true}),
        )
        .await
        .assert_json(200, &self.status(true));
        device
    }

    /// A computer that shows replies and important alerts itself and has
    /// just had input in another app.
    async fn computer(&self) -> Device {
        let device = pair(&self.pool, Kind::Device).await;
        self.alerts(&device, json!({"replies":true})).await;
        self.input(&device, 0, None, true).await;
        device
    }

    /// Reports input `ago` milliseconds before now.
    async fn input(&self, device: &Device, ago: u32, view: Option<&str>, computer: bool) {
        let report = json!({"input_ms_ago":ago,"view":view,"computer":computer});
        self.post_to(device, ALERTS, &report)
            .await
            .assert_json(200, r#"{"ok":true}"#);
    }

    /// Four minutes pass at `computer` without input.
    async fn idle(&self, computer: &Device) {
        let changed = sqlx::query(
            "UPDATE croffle.computer_inputs SET input_at = now() - interval '4 minutes' \
             WHERE device_id = $1",
        )
        .bind(computer.id)
        .execute(&self.pool)
        .await
        .expect("simulated absence");
        assert_eq!(changed.rows_affected(), 1);
    }

    /// Waits until exactly `count` alerts are withheld.
    async fn held(&self, count: usize) {
        let deadline = tokio::time::Instant::now() + CALL_WAIT;
        loop {
            let held: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.phone_alert_holds")
                .fetch_one(&self.pool)
                .await
                .expect("count withheld alerts");
            if usize::try_from(held) == Ok(count) {
                return;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "{held} alerts are withheld, not {count}"
            );
            tokio::time::sleep(TIMING.poll).await;
        }
    }

    async fn disconnected(&self, computer: &Device) -> bool {
        sqlx::query_scalar(
            "SELECT disconnected_at IS NOT NULL FROM croffle.computer_inputs WHERE device_id = $1",
        )
        .bind(computer.id)
        .fetch_one(&self.pool)
        .await
        .expect("the computer's last input")
    }

    async fn wait_disconnected(&self, computer: &Device, expected: bool) {
        let deadline = tokio::time::Instant::now() + CALL_WAIT;
        while self.disconnected(computer).await != expected {
            assert!(tokio::time::Instant::now() < deadline, "not {expected}");
            tokio::time::sleep(TIMING.poll).await;
        }
    }

    async fn replace(&self, device: &Device, token: &str) {
        self.post(device, &json!({ "send_token": token }))
            .await
            .assert_json(200, &self.status(true));
    }

    async fn finish(self) {
        self.engine.stop().await;
        self.gateway.stop().await;
        self.pool.close().await;
        self.db.drop_database().await;
    }
}

/// Only tests of chat notifications need a sender, bot and chat.
struct Fixture {
    service: Engine,
    session: i64,
    bot: i64,
    sender: i64,
}

impl std::ops::Deref for Fixture {
    type Target = Engine;

    fn deref(&self) -> &Engine {
        &self.service
    }
}

impl Fixture {
    async fn start() -> Self {
        Self::with_chat(Engine::start().await).await
    }

    /// No device needs time to send a receipt or report input before delivery.
    async fn short_grace() -> Self {
        let db = TestDb::migrated().await;
        let pool = db.pool().await;
        let timing = Timing {
            grace: TIMING.poll,
            ..TIMING
        };
        Self::with_chat(Engine::start_with(db, pool, timing).await).await
    }

    async fn with_chat(service: Engine) -> Self {
        let sender = pair(&service.pool, Kind::Device).await.id;
        let chat = Chat::new(
            service.pool.clone(),
            service.state.events().clone(),
            Ai::new(std::env::temp_dir().join("croffle-ai-unused")),
            Hub::default(),
        );
        let session = chat.create(sender, "Atlas").await.expect("create bot");
        let bot = chat.list(sender).await.expect("list bots").remove(0);
        Self {
            service,
            session,
            bot: bot.id,
            sender,
        }
    }

    /// Stores an event of `bot` in `session`; returns its cursor.
    async fn event_in(&self, session: i64, bot: i64, kind: &str, text: &str) -> i64 {
        let event = v1::Event {
            kind: kind.to_owned(),
            bot_id: bot,
            session_id: session,
            text: text.to_owned(),
            ..v1::Event::default()
        };
        let stored = self.state.events().append(self.sender, event).await;
        stored.expect("append event").cursor
    }

    /// Stores a gallery of one image that `bot` shows.
    async fn gallery(&self, bot: i64) {
        let event = v1::Event {
            kind: "assistant_images".to_owned(),
            bot_id: bot,
            session_id: self.session,
            image_count: 1,
            ..v1::Event::default()
        };
        let stored = self.state.events().append(self.sender, event).await;
        stored.expect("append a gallery");
    }

    async fn event(&self, kind: &str, text: &str) -> i64 {
        self.event_in(self.session, self.bot, kind, text).await
    }

    /// A finished turn that answers a user's message.
    async fn reply(&self) {
        self.event("user", "question").await;
        self.event("ai_started", "").await;
        self.event("assistant", "answer").await;
    }

    /// A turn that asks the user question `digit`, which is `status` by then
    /// and whose deadline is `minutes` from now.
    async fn ask(&self, digit: char, status: &str, minutes: i32) -> i64 {
        let prompt = json!({"questions":[{"title":"**Which** color?"}]});
        self.ask_with(digit, status, minutes, &prompt).await
    }

    /// [`Fixture::ask`] with the card of `prompt`.
    async fn ask_with(&self, digit: char, status: &str, minutes: i32, prompt: &Value) -> i64 {
        self.event("user", "question").await;
        let turn = self.event("ai_started", "").await;
        self.ask_in((self.session, turn), digit, (status, minutes), prompt)
            .await
    }

    /// [`Fixture::ask_with`] in the running `turn` of `session`.
    async fn ask_in(
        &self,
        (session, turn): (i64, i64),
        digit: char,
        (status, minutes): (&str, i32),
        prompt: &Value,
    ) -> i64 {
        let request = question_id(digit);
        sqlx::query(
            "INSERT INTO croffle.asking (request_id, session_id, bot_id, turn, requested_by, \
                 title, prompt, status, created_at, expires_at, closed_at) \
             VALUES ($1, $2, $3, $4, $5, $9, $8, $6, now() - interval '1 hour', \
                 now() + make_interval(mins => $7), \
                 CASE WHEN $6 <> 'pending' THEN now() END)",
        )
        .bind(&request)
        .bind(session)
        .bind(self.bot)
        .bind(turn)
        .bind(self.sender)
        .bind(status)
        .bind(minutes)
        .bind(prompt.to_string())
        .bind(prompt["title"].as_str().unwrap_or("Which one?"))
        .execute(&self.pool)
        .await
        .expect("store a question");
        self.event_in(session, self.bot, "ask_requested", &request)
            .await
    }

    /// Answers question `digit`.
    async fn resolve(&self, digit: char) {
        let closed = sqlx::query(
            "UPDATE croffle.asking SET status = 'answered', closed_at = now() \
             WHERE request_id = $1",
        )
        .bind(question_id(digit))
        .execute(&self.pool)
        .await
        .expect("answer a question");
        assert_eq!(closed.rows_affected(), 1);
    }

    /// A session that only a channel uses, whose title no device may see.
    async fn channel(&self) -> i64 {
        sqlx::query_scalar(
            "INSERT INTO croffle.sessions (bot_id, is_primary, title, channel_only) \
             VALUES ($1, false, $2, true) RETURNING id",
        )
        .bind(self.bot)
        .bind(PRIVATE_REPLY)
        .fetch_one(&self.pool)
        .await
        .expect("add a channel's session")
    }

    /// Starts a turn of the bot in `session` for the event `cause`, which
    /// keeps running.
    async fn turn(&self, session: i64, cause: &str) -> i64 {
        let turn = self.event_in(session, self.bot, "ai_started", cause).await;
        sqlx::query(
            "UPDATE croffle.sessions SET ai_turn = $2, cancel_requested = false, \
                 lease = nextval('croffle.session_leases'), \
                 lease_expires = now() + interval '1 hour' WHERE id = $1",
        )
        .bind(session)
        .bind(turn)
        .execute(&self.pool)
        .await
        .expect("run the turn");
        turn
    }

    /// Asks for an approval in `session`, bound to `turn` unless a user typed
    /// the action; returns its ID and its event's cursor.
    async fn approval(&self, session: i64, turn: Option<i64>) -> (i64, i64) {
        let action = format!("/run echo {PRIVATE_REPLY}");
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.approvals (session_id, requested_by, action, ai_turn) \
             VALUES ($1, $2, $3, $4) RETURNING id",
        )
        .bind(session)
        .bind(self.sender)
        .bind(&action)
        .bind(turn)
        .fetch_one(&self.pool)
        .await
        .expect("store an approval");
        let event = v1::Event {
            kind: "approval_requested".to_owned(),
            bot_id: self.bot,
            session_id: session,
            approval_id: id,
            text: action,
            ..v1::Event::default()
        };
        let stored = self.state.events().append(self.sender, event).await;
        (id, stored.expect("append an approval").cursor)
    }

    /// Approves or denies approval `id`.
    async fn decide(&self, id: i64, state: &str) {
        sqlx::query(
            "UPDATE croffle.approvals SET state = $2, decided_by = $3, decided_at = now() \
             WHERE id = $1",
        )
        .bind(id)
        .bind(state)
        .bind(self.sender)
        .execute(&self.pool)
        .await
        .expect("decide an approval");
    }

    fn answer_next(&self, status: StatusCode) {
        self.answers.lock().expect("lock").push_back(status);
    }

    async fn call(&mut self) -> Call {
        tokio::time::timeout(CALL_WAIT, self.service.calls.recv())
            .await
            .expect("a notification in time")
            .expect("the gateway is alive")
    }

    /// The tokens of the next `count` notifications, sorted.
    async fn tokens(&mut self, count: usize) -> Vec<String> {
        let mut tokens = Vec::with_capacity(count);
        for _ in 0..count {
            tokens.push(self.call().await.token);
        }
        tokens.sort();
        tokens
    }

    async fn no_call(&mut self, wait: Duration) {
        if let Ok(call) = tokio::time::timeout(wait, self.service.calls.recv()).await {
            panic!("unexpected notification: {call:?}");
        }
    }

    /// Nothing comes any more, `failed` is not tried again either. On a busy
    /// machine that may have happened before the test ended the retries.
    async fn no_retry(&mut self, failed: &Call) {
        while let Ok(retry) = self.service.calls.try_recv() {
            assert_eq!(retry.id, failed.id);
        }
        self.no_call(NO_RETRY).await;
    }

    async fn connect(&self, device: &Device) -> Ws {
        Ws::connect(self.engine.addr(), &device.key, 0).await.0
    }

    async fn finish(self) {
        self.service.finish().await;
    }
}

/// The engine state of `pool` with the gateway at `origin`.
fn with_gateway(pool: &PgPool, origin: &str, timing: Timing) -> AppState {
    let client = outbound::client().expect("outbound client");
    let mut state = AppState::new(pool.clone());
    state.notifications = Notifications::new(client, origin, timing).expect("gateway origin");
    state
}

async fn pair(pool: &PgPool, kind: Kind) -> Device {
    let auth = Auth::new(pool.clone());
    let token = auth.issue(kind).await.expect("issue a pairing token");
    let paired = auth
        .redeem(&token, kind, IpAddr::V4(Ipv4Addr::LOCALHOST))
        .await
        .expect("redeem the pairing token");
    Device {
        id: paired.id,
        key: paired.key,
    }
}

/// Seed an existing pairing on schemas that predate account-bound issuance.
async fn legacy_device(pool: &PgPool, byte: u8) -> Device {
    let key = hex::encode([byte; 32]);
    let id = sqlx::query_scalar(
        "INSERT INTO croffle.devices (kind, key_hash) \
         VALUES ('device', sha256(decode($1, 'hex'))) RETURNING id",
    )
    .bind(&key)
    .fetch_one(pool)
    .await
    .expect("insert a legacy device");
    Device { id, key }
}

fn bearer(key: &str) -> String {
    format!("Authorization: Bearer {key}")
}

/// Reads `ws`, which answers its pings, as a page in the foreground does.
async fn read(ws: &mut Ws) {
    loop {
        ws.next().await;
    }
}

fn token_dir() -> PathBuf {
    Path::new(&std::env::var_os(ai::HOME).expect("AI home")).join("notifications")
}

/// The sealed token files, sorted by name.
fn sealed() -> Vec<Vec<u8>> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(token_dir())
        .expect("read the token directory")
        .map(|entry| entry.expect("directory entry").path())
        .collect();
    paths.sort();
    paths
        .iter()
        .map(|path| std::fs::read(path).expect("read a sealed token"))
        .collect()
}

#[tokio::test]
async fn routes_need_an_active_device_and_strict_bodies() {
    let db = TestDb::migrated().await;
    let pool = db.pool().await;
    let engine = TestServer::start(pool.clone()).await;
    let device = pair(&pool, Kind::Device).await;
    let node = pair(&pool, Kind::Node).await;
    let revoked = pair(&pool, Kind::Device).await;
    let auth = Auth::new(pool.clone());
    auth.revoke(revoked.id).await.expect("revoke");

    let send = async |headers: &[&str], body: Option<&str>| match body {
        None => support::request(engine.addr(), "GET", ROUTE, headers).await,
        Some(body) => support::request_with_body(engine.addr(), "POST", ROUTE, headers, body).await,
    };
    let off = r#"{"send_token":null}"#;
    for body in [None, Some(off)] {
        send(&[JSON], body)
            .await
            .assert_json(401, r#"{"error":"unauthorized"}"#);
        send(&[JSON, &bearer(&revoked.key)], body)
            .await
            .assert_json(401, r#"{"error":"unauthorized"}"#);
        send(&[JSON, &bearer(&node.key)], body)
            .await
            .assert_json(403, r#"{"error":"forbidden"}"#);
        // Without a gateway, turning them off still works.
        send(&[JSON, &bearer(&device.key)], body)
            .await
            .assert_json(200, r#"{"gateway":null,"enabled":false,"test":true}"#);
    }

    let node_auth = bearer(&node.key);
    let revoked_auth = bearer(&revoked.key);
    for (headers, status) in [
        (&[JSON][..], 401),
        (&[JSON, &node_auth][..], 403),
        (&[JSON, &revoked_auth][..], 401),
    ] {
        assert_eq!(
            support::request(engine.addr(), "GET", ALERTS, headers)
                .await
                .status,
            status
        );
        assert_eq!(
            support::request_with_body(
                engine.addr(),
                "POST",
                ALERTS,
                headers,
                r#"{"replies":true}"#
            )
            .await
            .status,
            status
        );
        assert_eq!(
            support::request(engine.addr(), "GET", BINDING, headers)
                .await
                .status,
            status
        );
        assert_eq!(
            support::request_with_body(
                engine.addr(),
                "POST",
                PREVIEW,
                headers,
                r#"{"cursor":"1"}"#
            )
            .await
            .status,
            status
        );
        for body in [r#"{"web":false}"#, r#"{"web":true}"#] {
            assert_eq!(
                support::request_with_body(engine.addr(), "POST", TEST, headers, body)
                    .await
                    .status,
                status
            );
        }
    }
    let auth = bearer(&device.key);
    // Without a gateway, and for Web Push over plain HTTP.
    for body in [r#"{"web":false}"#, r#"{"web":true}"#] {
        support::request_with_body(engine.addr(), "POST", TEST, &[JSON, &auth], body)
            .await
            .assert_json(200, r#"{"result":"not_configured"}"#);
    }
    for body in ["{}", r#"{"web":1}"#, r#"{"web":false,"device":1}"#] {
        support::request_with_body(engine.addr(), "POST", TEST, &[JSON, &auth], body)
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
    }
    // The retired HTTP endpoint has no method dispatch, even for paired keys.
    assert_eq!(
        support::raw_request(engine.addr(), "POST", BINDING, &[&auth])
            .await
            .status,
        404
    );
    for body in [r#"{"cursor":1}"#, r#"{"cursor":"1","binding":"x"}"#] {
        support::request_with_body(engine.addr(), "POST", PREVIEW, &[JSON, &auth], body)
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
    }
    for body in [
        "{}",
        r#"{"important":null}"#,
        r#"{"legacy":true,"replies":false}"#,
        r#"{"scheduled":false,"scheduled":true}"#,
        r#"{"chat":"chat:01","mode":"always"}"#,
        r#"{"chat":"chat:9223372036854775808","mode":"muted"}"#,
        r#"{"chat":"room:INVALID","mode":"muted"}"#,
        r#"{"chat":"chat:1","mode":"other"}"#,
        r#"{"important":false,"device":1}"#,
        r#"{"view":"inbox"}"#,
        r#"{"view":"other","tab":"a"}"#,
        r#"{"tab":"a"}"#,
        r#"{"view":null,"tab":""}"#,
        r#"{"phone_after":0}"#,
        r#"{"phone_after":2}"#,
        r#"{"phone_after":11}"#,
        r#"{"phone_after":-3}"#,
        r#"{"phone_after":65539}"#,
        r#"{"phone_after":"3"}"#,
        r#"{"phone_after":null}"#,
        r#"{"phone_after":3,"replies":true}"#,
        r#"{"input_ms_ago":0,"view":null}"#,
        r#"{"input_ms_ago":0,"computer":true}"#,
        r#"{"view":null,"computer":true}"#,
        r#"{"input_ms_ago":60001,"view":null,"computer":true}"#,
        r#"{"input_ms_ago":-1,"view":null,"computer":true}"#,
        r#"{"input_ms_ago":0,"view":"other","computer":true}"#,
        r#"{"input_ms_ago":0,"view":"chat:0","computer":true}"#,
        r#"{"input_ms_ago":0,"view":null,"computer":null}"#,
        r#"{"input_ms_ago":0,"view":null,"computer":true,"tab":"a"}"#,
        r#"{"language":"fr"}"#,
        r#"{"language":"KO"}"#,
        r#"{"language":null}"#,
        r#"{"language":"ko","replies":true}"#,
    ] {
        support::request_with_body(engine.addr(), "POST", ALERTS, &[JSON, &auth], body)
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
    }
    for minutes in [1, 5, 10, 3] {
        support::request_with_body(
            engine.addr(),
            "POST",
            ALERTS,
            &[JSON, &auth],
            &json!({ "phone_after": minutes }).to_string(),
        )
        .await
        .assert_json(
            200,
            &format!(
                r#"{{"important":true,"replies":false,"scheduled":false,"chats":{{}},"phone_after":{minutes}}}"#
            ),
        );
    }
    let (earlier, revoke) = ("a".repeat(64), format!("r1.{}", "a".repeat(64)));
    let (short, long) = ("a".repeat(63), "a".repeat(6145));
    for body in [
        "{}".to_owned(),
        "[]".to_owned(),
        r#"{"send_token":1}"#.to_owned(),
        r#"{"send_token":""}"#.to_owned(),
        r#"{"send_token":null,"device":1}"#.to_owned(),
        json!({ "send_token": earlier }).to_string(),
        json!({ "send_token": revoke }).to_string(),
        json!({ "send_token": format!("s1.{short}") }).to_string(),
        json!({ "send_token": format!("s1.{long}") }).to_string(),
        json!({"send_token":null,"preview_key":hex::encode(PREVIEW_KEY)}).to_string(),
        json!({"send_token":null,"push_only":true}).to_string(),
        json!({"send_token":token('a'),"push_only":null}).to_string(),
        json!({"send_token":token('a'),"preview_key":null}).to_string(),
        json!({"send_token":token('a'),"preview_key":"AB".repeat(32)}).to_string(),
        json!({"send_token":token('a'),"preview_key":"0".repeat(63)}).to_string(),
        json!({"send_token":token('a'),"preview_key":"0".repeat(65)}).to_string(),
        json!({"send_token":token('a'),"preview_key":"g".repeat(64)}).to_string(),
        json!({"send_token":token('a'),"preview_key":PREVIEW_KEY}).to_string(),
    ] {
        send(&[JSON, &auth], Some(&body))
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
    }
    for valid in [token('a'), longest()] {
        let body = json!({ "send_token": valid }).to_string();
        send(&[JSON, &auth], Some(&body))
            .await
            .assert_json(503, r#"{"error":"unavailable"}"#);
    }
    let oversized = json!({ "send_token": "a".repeat(http::MAX_NOTIFICATIONS_BYTES) }).to_string();
    send(&[JSON, &auth], Some(&oversized))
        .await
        .assert_json(413, r#"{"error":"payload_too_large"}"#);

    engine.stop().await;
    pool.close().await;
    db.drop_database().await;
}

fn live_alert(response: RawResponse) -> Value {
    assert_eq!(response.status, 200, "{response:?}");
    serde_json::from_str(&response.body).expect("live alert")
}

#[tokio::test]
async fn chat_link_titles_are_rendered_once_in_push_and_live_previews() {
    isolated(
        "chat_link_titles_are_rendered_once_in_push_and_live_previews",
        async {
            let mut fx = Fixture::short_grace().await;
            let phone = fx.phone(&token('a')).await;
            let binding = fx.binding(&phone).await;
            sqlx::query("UPDATE croffle.sessions SET title = $2 WHERE id = $1")
                .bind(fx.session)
                .bind(croffle_engine_records::chat::tree::NEW_CHAT)
                .execute(&fx.pool)
                .await
                .expect("use the first message title");
            let raw_title = format!("#[42:%23%5B7:Nested%5D] #[8:{}] tail", "%40".repeat(40));
            let chat = format!("##[7:Nested] #{} tail", "@".repeat(40));
            fx.watch().await;
            let first = fx.event("user", &raw_title).await;
            fx.event("ai_started", "").await;
            fx.event("assistant_part", "**#[42:%23%5B7:").await;
            let raw_reply = "Nested%5D]** #[8:%25%5B%5D%40%23]";
            let cursor = fx.event("assistant", raw_reply).await;
            let expected = json!({
                "kind":"reply_finished", "session_id":fx.session.to_string(), "binding":binding,
                "title":format!("{chat} · Atlas"), "body":"##[7:Nested] #%[]@#"
            });
            assert_eq!(fx.call().await.decrypt(&PREVIEW_KEY), expected);
            assert_eq!(live_alert(fx.preview(&phone, cursor).await), expected);

            let mut prompt = card("text", "#[42:%23%5B7:Nested%5D]");
            prompt["title"] = json!("#[8:%2523]");
            let asked = fx.ask_with('1', "pending", 15, &prompt).await;
            let expected = json!({
                "kind":"answer_needed", "session_id":fx.session.to_string(), "binding":binding,
                "title":format!("{chat} · Atlas · Answer needed"),
                "body":"#%23 · ##[7:Nested]",
                "question":{"request_id":question_id('1'), "mode":"text"}
            });
            assert_eq!(fx.call().await.decrypt(&PREVIEW_KEY), expected);
            assert_eq!(live_alert(fx.preview(&phone, asked).await), expected);
            let stored: Vec<String> = sqlx::query_scalar(
                "SELECT text FROM croffle.events WHERE cursor = ANY($1) ORDER BY cursor",
            )
            .bind(vec![first, cursor])
            .fetch_all(&fx.pool)
            .await
            .expect("stored messages");
            assert_eq!(stored, vec![raw_title, raw_reply.to_owned()]);
            let stored_prompt: String =
                sqlx::query_scalar("SELECT prompt FROM croffle.asking WHERE request_id = $1")
                    .bind(question_id('1'))
                    .fetch_one(&fx.pool)
                    .await
                    .expect("stored question");
            assert_eq!(
                serde_json::from_str::<Value>(&stored_prompt).expect("prompt"),
                prompt
            );
            let explicit = "#[42:%2523]";
            sqlx::query("UPDATE croffle.sessions SET title = $2 WHERE id = $1")
                .bind(fx.session)
                .bind(explicit)
                .execute(&fx.pool)
                .await
                .expect("an explicit title stays literal");
            assert_eq!(
                live_alert(fx.preview(&phone, cursor).await)["title"],
                format!("{explicit} · Atlas")
            );
            fx.finish().await;
        },
    )
    .await;
}

#[tokio::test]
async fn live_previews_follow_the_pairing_without_a_push_registration() {
    isolated("live_previews_follow_the_pairing_without_a_push_registration", async {
        let db = TestDb::create().await;
        let pool = db.pool().await;
        db::migrator().run_to(75, pool.raw()).await.expect("migrate to preview settings");
        let tab = legacy_device(&pool, 0xde).await;
        let phone = legacy_device(&pool, 0xad).await;
        sqlx::query(
            "INSERT INTO croffle.notifications (device_id, scope, generation) \
             VALUES ($1, 'https://gateway.example.com', $2)",
        )
        .bind(phone.id).bind("a".repeat(64)).execute(&pool).await.expect("existing opt-in");
        let tab_binding: String = sqlx::query_scalar(
            "UPDATE croffle.devices SET notification_previews = false WHERE id = $1 RETURNING notification_binding",
        )
        .bind(tab.id).fetch_one(&pool).await.expect("existing pairing");
        db::migrate(&pool).await.expect("upgrade existing pairings");
        // No real key or sealed file in this migration fixture. The
        // pairing's migrated preference survives loss of its token.
        sqlx::query("DELETE FROM croffle.notifications WHERE device_id = $1")
            .bind(phone.id).execute(&pool).await.expect("forget old registration");
        let fx = Fixture::with_chat(Engine::start_with(db, pool, TIMING).await).await;
        let mac = pair(&fx.pool, Kind::Device).await;
        let all = json!({"important":true,"replies":true,"scheduled":true,"chats":{},"phone_after":3});
        assert_eq!(fx.alerts(&phone, json!({"legacy":false})).await, all);
        assert_eq!(fx.alerts(&tab, json!({"legacy":true})).await, all);
        assert_eq!(fx.alerts(&mac, json!({"replies":true,"scheduled":true})).await, all);
        let binding = fx.binding(&mac).await;
        assert_ne!(tab_binding, binding);
        assert_eq!(fx.binding(&tab).await, tab_binding);
        fx.get(&mac).await.assert_json(200, &fx.status(false));

        let member: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.bots (name, created_by) VALUES ('Aster', $1) RETURNING id",
        )
        .bind(fx.sender).fetch_one(&fx.pool).await.expect("group member");
        let group: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.sessions (bot_id, members, is_primary, title) \
             VALUES ($1, ARRAY[$1, $2], false, 'Team') RETURNING id",
        )
        .bind(fx.bot).bind(member).fetch_one(&fx.pool).await.expect("group chat");
        let asked = fx.event_in(group, fx.bot, "user", "status?").await;
        fx.event_in(group, member, "ai_started", &asked.to_string()).await;
        fx.event_in(group, member, "assistant_part", "**See ").await;
        let cursor = fx.event_in(group, member, "assistant", "[the guide](https://example.com)**").await;
        assert_eq!(live_alert(fx.preview(&mac, cursor).await), json!({
            "kind":"reply_finished", "session_id":group.to_string(), "binding":binding,
            "title":"Team · Aster", "body":"See the guide"
        }));
        assert_eq!(live_alert(fx.preview(&tab, cursor).await), json!({
            "kind":"reply_finished", "session_id":group.to_string(), "binding":tab_binding,
            "title":"Team · Aster", "body":"See the guide"
        }));
        for bad in [format!("+{cursor}"), format!("0{cursor}"), "0".into(), "9223372036854775808".into()] {
            fx.post_to(&mac, PREVIEW, &json!({"cursor":bad})).await.assert_json(400, r#"{"error":"invalid"}"#);
        }

        let bot: String = sqlx::query_scalar("SELECT name FROM croffle.bots WHERE id = $1")
            .bind(fx.bot).fetch_one(&fx.pool).await.expect("bot name");
        // Removing hidden characters must not reveal a credential.
        fx.event("ai_started", "").await;
        let masked = format!("Bear\u{200b}er {}", "ab12".repeat(5));
        let cursor = fx.event("assistant", &masked).await;
        assert_eq!(live_alert(fx.preview(&mac, cursor).await), json!({
            "kind":"reply_finished", "session_id":fx.session.to_string(), "binding":binding,
            "title":"Croffle", "body":"Reply finished"
        }));

        let scheduled = fx.event("scheduled", "private instructions").await;
        fx.event("ai_started", &scheduled.to_string()).await;
        // Sending a notice splits the reply like any tool. One that arrives
        // meanwhile does not, nor does bringing in members, which the chat
        // does not show.
        fx.event("ai_boundary", "6").await;
        fx.event("notice_sent", "private fact").await;
        fx.event("ai_boundary", "12").await;
        fx.event("notice", "private fact").await;
        fx.event("ai_tool", "/room call 2 3").await;
        fx.event("result", "ok").await;
        let cursor = fx.event("assistant", &format!("Told. {}", "가𐐀".repeat(61))).await;
        assert_eq!(live_alert(fx.preview(&mac, cursor).await), json!({
            "kind":"reply_finished", "session_id":fx.session.to_string(), "binding":binding,
            "title":format!("{bot} · Scheduled"), "body":"가𐐀".repeat(60), "scheduled":true
        }));
        let question = fx.ask('a', "pending", 15).await;
        assert_eq!(live_alert(fx.preview(&mac, question).await), json!({
            "kind":"answer_needed", "session_id":fx.session.to_string(), "binding":binding,
            "title":format!("{bot} · Answer needed"), "body":"Which color?"
        }));
        fx.resolve('a').await;
        // A quick answer names exactly this question, and only when the body
        // tells all of it and its card's title. Otherwise the body stays the
        // question alone.
        for (digit, kind, mode) in [
            ('1', "text", "text"),
            ('2', "boolean", "boolean"),
            ('3', "single_select", "choice"),
        ] {
            let cursor = fx.ask_with(digit, "pending", 15, &card(kind, "Which city?")).await;
            if digit == '1' {
                sqlx::query("UPDATE croffle.asking SET expires_at = NULL WHERE request_id = $1")
                    .bind(question_id(digit)).execute(&fx.pool).await.expect("untimed card");
                fx.event("assistant", "").await;
            }
            assert_eq!(live_alert(fx.preview(&mac, cursor).await), json!({
                "kind":"answer_needed", "session_id":fx.session.to_string(), "binding":binding,
                "title":format!("{bot} · Answer needed"), "body":"Trip · Which city?",
                "question":{"request_id":question_id(digit), "mode":mode}
            }));
        }
        let mut described = card("boolean", "Go on?");
        described["description"] = json!("This cannot be undone.");
        let mut oversized = card("text", "Which city?");
        oversized["questions"][0]["placeholder"] = json!("x".repeat(8192));
        for (digit, prompt, title, body) in [
            ('4', described, None, "Go on?".to_owned()),
            ('5', oversized, None, "Which city?".to_owned()),
            ('6', card("text", &"봄".repeat(121)), None, "봄".repeat(120)),
            ('7', card("text", &masked), Some("Croffle"), "Answer needed".to_owned()),
            // With "Trip · " one character too many.
            ('8', card("boolean", &"봄".repeat(114)), None, "봄".repeat(114)),
        ] {
            let cursor = fx.ask_with(digit, "pending", 15, &prompt).await;
            let title = title.map_or_else(|| format!("{bot} · Answer needed"), str::to_owned);
            assert_eq!(live_alert(fx.preview(&mac, cursor).await), json!({
                "kind":"answer_needed", "session_id":fx.session.to_string(), "binding":binding,
                "title":title, "body":body
            }));
        }
        let expired = fx.ask('b', "pending", -1).await;
        let assignment = fx.event("assignment", "internal").await;
        fx.event("ai_started", &assignment.to_string()).await;
        let delegated = fx.event("assistant", "for another bot").await;
        let channel: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.sessions (bot_id, is_primary, title, channel_only) \
             VALUES ($1, false, 'Channel', true) RETURNING id",
        )
        .bind(fx.bot).fetch_one(&fx.pool).await.expect("channel");
        fx.event_in(channel, fx.bot, "ai_started", "").await;
        let private = fx.event_in(channel, fx.bot, "assistant", "channel reply").await;
        for cursor in [asked, scheduled, question, expired, delegated, private] {
            fx.preview(&mac, cursor).await.assert_json(400, r#"{"error":"invalid"}"#);
        }
        fx.finish().await;
    }).await;
}

/// The same event reaches each device in the language of its app. A direct
/// chat is named before its bot, once it has a title to show.
#[tokio::test]
async fn alerts_name_the_chat_first_in_the_language_of_each_device() {
    isolated(
        "alerts_name_the_chat_first_in_the_language_of_each_device",
        async {
            let mut fx = Fixture::start().await;
            let korean = fx.phone(&token('a')).await;
            fx.phone(&token('b')).await;
            for language in ["ko", "en", "ko"] {
                fx.post_to(&korean, ALERTS, &json!({"language":language}))
                    .await
                    .assert_json(200, r#"{"ok":true}"#);
            }
            let bot: String = sqlx::query_scalar("SELECT name FROM croffle.bots WHERE id = $1")
                .bind(fx.bot)
                .fetch_one(&fx.pool)
                .await
                .expect("bot name");
            let pool = fx.pool.clone();
            let title = async |session: i64, title: &str| {
                sqlx::query("UPDATE croffle.sessions SET title = $2 WHERE id = $1")
                    .bind(session)
                    .bind(title)
                    .execute(&pool)
                    .await
                    .expect("rename the chat");
            };
            let long = "길".repeat(80);
            title(fx.session, &long).await;
            fx.watch().await;
            let turn = fx.turn(fx.session, "").await;
            let (_, approval) = fx.approval(fx.session, Some(turn)).await;
            let mut calls = [fx.call().await, fx.call().await];
            calls.sort_by(|a, b| a.token.cmp(&b.token));
            for (call, label, body) in [
                (&calls[0], "승인 필요", "채팅을 열어 요청을 확인해 주세요."),
                (
                    &calls[1],
                    "Approval needed",
                    "Open the chat to review this request.",
                ),
            ] {
                let alert = call.decrypt(&PREVIEW_KEY);
                let suffix = format!(" · {bot} · {label}");
                let kept = 96 - suffix.chars().count();
                let shown = "길".repeat(kept.min(80));
                assert_eq!(alert["title"], format!("{shown}{suffix}"));
                assert_eq!(alert["body"], body);
                assert!(alert.get("language").is_none());
            }
            let live = live_alert(fx.preview(&korean, approval).await);
            assert_eq!(live, calls[0].decrypt(&PREVIEW_KEY));

            // Unnamed, it goes by its first message, but not by a typed action.
            fx.event("user", "Plan a trip").await;
            title(fx.session, "New chat").await;
            assert_eq!(
                live_alert(fx.preview(&korean, approval).await)["title"],
                format!("Plan a trip · {bot} · 승인 필요")
            );
            let unnamed: i64 = sqlx::query_scalar(
                "INSERT INTO croffle.sessions (bot_id, is_primary, title) \
             VALUES ($1, false, 'New chat') RETURNING id",
            )
            .bind(fx.bot)
            .fetch_one(&fx.pool)
            .await
            .expect("a second chat");
            let reply = async |text: &str| {
                fx.event_in(unnamed, fx.bot, "ai_started", "").await;
                let cursor = fx.event_in(unnamed, fx.bot, "assistant", text).await;
                live_alert(fx.preview(&korean, cursor).await)
            };
            assert_eq!(reply("답").await["title"], bot);
            fx.event_in(unnamed, fx.bot, "user", "/run deploy").await;
            assert_eq!(reply("답").await["title"], bot);
            title(unnamed, "Trip").await;
            let named = reply("<!-- nothing to show -->").await;
            assert_eq!(named["title"], format!("Trip · {bot}"));
            assert_eq!(named["body"], "답장 완료");
            fx.finish().await;
        },
    )
    .await;
}

#[tokio::test]
async fn live_policy_is_per_pairing_and_each_foreground_tab_has_its_own_lease() {
    isolated(
        "live_policy_is_per_pairing_and_each_foreground_tab_has_its_own_lease",
        async {
            let fx = Fixture::start().await;
            let first = pair(&fx.pool, Kind::Device).await;
            let other = pair(&fx.pool, Kind::Device).await;
            let chat = format!("chat:{}", fx.session);
            let defaults = json!({"important":true,"replies":false,"scheduled":false,"chats":{},"phone_after":3});
            let status =
                support::request(fx.engine.addr(), "GET", ALERTS, &[&bearer(&first.key)]).await;
            assert_eq!(live_alert(status), defaults);
            assert_eq!(fx.alerts(&first, json!({"legacy":false})).await, defaults);
            assert_eq!(fx.alerts(&first, json!({"legacy":true})).await, defaults);
            fx.event("ai_started", "").await;
            let reply = fx.event("assistant", "answer").await;
            let prompt = fx.event("scheduled", "private").await;
            fx.event("ai_started", &prompt.to_string()).await;
            let scheduled = fx.event("assistant", "scheduled answer").await;
            let question = fx.ask('a', "pending", 15).await;

            let check = async |cursor, expected| {
                assert_eq!(fx.preview(&first, cursor).await.status, expected);
            };
            check(reply, 400).await;
            check(scheduled, 400).await;
            check(question, 200).await;
            fx.alerts(&first, json!({"replies":true})).await;
            check(reply, 200).await;
            check(scheduled, 400).await;
            fx.alerts(
                &first,
                json!({"replies":false,"scheduled":true,"important":false}),
            )
            .await;
            check(reply, 400).await;
            check(scheduled, 200).await;
            check(question, 400).await;

            let prefs = fx
                .alerts(&first, json!({"chat":chat,"mode":"always"}))
                .await;
            assert_eq!(prefs["chats"][&chat], "always");
            check(question, 200).await;
            check(reply, 200).await;
            fx.alerts(&first, json!({"tab":"one","view":chat})).await;
            fx.alerts(&first, json!({"tab":"two","view":"inbox"})).await;
            check(reply, 400).await;
            fx.alerts(&first, json!({"tab":"two","view":null})).await;
            check(question, 400).await;
            assert_eq!(fx.preview(&other, question).await.status, 200);
            fx.alerts(&first, json!({"tab":"one","view":"chat:987"}))
                .await;
            check(question, 200).await;
            fx.alerts(&first, json!({"tab":"two","view":"inbox"})).await;
            check(question, 400).await;
            sqlx::query("UPDATE croffle.alert_views SET expires_at = now() WHERE device_id = $1")
                .bind(first.id)
                .execute(&fx.pool)
                .await
                .expect("simulated expiry");
            check(question, 200).await;

            fx.alerts(&first, json!({"chat":chat,"mode":"muted"})).await;
            check(scheduled, 400).await;
            let prefs = fx
                .alerts(&first, json!({"chat":chat,"mode":"default"}))
                .await;
            assert_eq!(prefs["chats"], json!({}));
            check(scheduled, 200).await;
            check(question, 400).await;
            fx.get(&first).await.assert_json(200, &fx.status(false));
            fx.finish().await;
        },
    )
    .await;
}

#[tokio::test]
async fn mobile_push_obeys_policy_not_socket_receipts_and_rechecks_during_retries() {
    isolated(
        "mobile_push_obeys_policy_not_socket_receipts_and_rechecks_during_retries",
        async {
            let mut fx = Fixture::start().await;
            let phone = pair(&fx.pool, Kind::Device).await;
            fx.post(&phone, &json!({"send_token":token('a'),"push_only":true}))
                .await
                .assert_json(200, &fx.status(true));
            let chat = format!("chat:{}", fx.session);
            let other = fx.register(&token('b')).await;
            fx.alerts(&other, json!({"tab":"one","view":"inbox"})).await;
            fx.watch().await;
            let mut ws = fx.connect(&phone).await;
            tokio::select! {
                () = read(&mut ws) => {}
                () = async {
                    fx.reply().await;
                    fx.no_call(QUIET).await;
                    fx.alerts(&phone, json!({"tab":"one","view":"chat:987"})).await;
                    fx.ask('1', "pending", 15).await;
                    assert_eq!(fx.call().await.token, token('a'));
                    fx.alerts(&phone, json!({"tab":"one","view":chat})).await;
                    fx.alerts(&other, json!({"tab":"one","view":null})).await;
                    fx.ask('2', "pending", 15).await;
                    assert_eq!(fx.call().await.token, token('b'));
                    fx.no_call(QUIET).await;
                } => {}
            }
            drop(ws);
            fx.alerts(&phone, json!({"tab":"one","view":null})).await;
            fx.alerts(&other, json!({"chat":chat,"mode":"muted"})).await;
            fx.alerts(&phone, json!({"chat":chat,"mode":"always"}))
                .await;
            fx.answer_next(StatusCode::BAD_GATEWAY);
            fx.reply().await;
            let failed = fx.call().await;
            assert_eq!(failed.token, token('a'));
            let _open = fx.connect(&phone).await;
            fx.alerts(&phone, json!({"tab":"one","view":"inbox"})).await;
            fx.no_retry(&failed).await;
            fx.finish().await;
        },
    )
    .await;
}

/// An app that goes to the background closes its connection and is suspended
/// before it can withdraw the chat it showed, which must not keep the reply
/// quiet that the user left for.
#[tokio::test]
async fn a_phone_that_left_its_chat_is_alerted_without_waiting_for_the_lease() {
    isolated(
        "a_phone_that_left_its_chat_is_alerted_without_waiting_for_the_lease",
        async {
            let mut fx = Fixture::start().await;
            let phone = fx.phone(&token('a')).await;
            let computer = fx.register(&token('b')).await;
            let chat = format!("chat:{}", fx.session);
            fx.watch().await;
            let first = fx.connect(&phone).await;
            let second = fx.connect(&phone).await;
            for device in [&phone, &computer] {
                fx.alerts(device, json!({"tab":"one","view":chat})).await;
            }
            fx.reply().await;
            fx.no_call(QUIET).await;
            drop(first);
            fx.reply().await;
            fx.no_call(QUIET).await;

            drop(second);
            fx.reply().await;
            assert_eq!(fx.call().await.token, token('a'));
            // A computer's tab keeps its lease through a reload.
            drop(fx.connect(&computer).await);
            fx.reply().await;
            assert_eq!(fx.call().await.token, token('a'));
            fx.no_call(QUIET).await;

            // Back in the chat, it is seen there again.
            let _back = fx.connect(&phone).await;
            fx.alerts(&phone, json!({"tab":"one","view":chat})).await;
            fx.reply().await;
            fx.no_call(QUIET).await;
            fx.finish().await;
        },
    )
    .await;
}

#[tokio::test]
async fn inbox_alerts_are_open_only_and_do_not_replay_or_retry_resolved_items() {
    isolated(
        "inbox_alerts_are_open_only_and_do_not_replay_or_retry_resolved_items",
        async {
            let mut fx = Fixture::short_grace().await;
            let phone = pair(&fx.pool, Kind::Device).await;
            let tab = pair(&fx.pool, Kind::Device).await;
            fx.post(&phone, &json!({"send_token":token('a'),"preview_key":hex::encode(PREVIEW_KEY)}))
                .await
                .assert_json(200, &fx.status(true));
            let expected = json!({
                "kind":"answer_needed", "binding":fx.binding(&phone).await,
                "session_id":"inbox", "title":"Croffle", "body":"Open your Inbox to see what’s new."
            });

            fx.event("ai_started", "").await;
            fx.event("ai_failed", "unavailable").await;
            fx.watch().await;
            fx.no_call(QUIET).await;
            fx.event("user", "a question").await;
            fx.event("ai_started", "").await;
            fx.answer_next(StatusCode::BAD_GATEWAY);
            let failed = fx.event("ai_failed", "limited").await;
            let id = format!("failure:{failed}");
            let first = fx.call().await;
            assert_eq!(first.decrypt(&PREVIEW_KEY), expected);
            let item = json!({"item":id});
            assert_eq!(fx.post_to(&phone, PREVIEW, &item).await.status, 400);
            // An open phone app drops its pushes and shows these itself.
            let mobile = fx.phone(&token('b')).await;
            let in_app = live_alert(fx.post_to(&mobile, PREVIEW, &item).await);
            assert_eq!(in_app["session_id"], "inbox");
            Auth::new(fx.pool.clone())
                .revoke(mobile.id)
                .await
                .expect("revoke");
            let mut preview = live_alert(fx.post_to(&tab, PREVIEW, &item).await);
            assert_eq!(preview["binding"], fx.binding(&tab).await);
            preview["binding"] = expected["binding"].clone();
            assert_eq!(preview, expected);
            fx.post_to(&tab, "/api/inbox", &json!({"resolve":id})).await
                .assert_json(200, r#"{"ok":true}"#);
            assert_eq!(fx.post_to(&tab, PREVIEW, &item).await.status, 400);
            fx.no_retry(&first).await;

            // Unlike a chat reply, a friend request never has a log
            // cursor. Changing the display name must not notify again.
            let friend: String = sqlx::query_scalar(
                "INSERT INTO croffle.users (name, username, provisioned) VALUES ($1, 'friend', true) RETURNING id",
            )
            .bind(PRIVATE_REPLY)
            .fetch_one(&fx.pool)
            .await
            .expect("create a friend");
            sqlx::query(
                "INSERT INTO croffle.friends (left_id,right_id,requested_by) \
                 SELECT least(id,$1), greatest(id,$1), $1 FROM croffle.users WHERE is_primary",
            )
            .bind(&friend)
            .execute(&fx.pool)
            .await
            .expect("incoming request");
            let request = fx.call().await;
            assert_ne!(request.id, first.id);
            assert_eq!(request.decrypt(&PREVIEW_KEY), expected);
            sqlx::query("UPDATE croffle.users SET name = 'Renamed' WHERE id = $1")
                .bind(&friend)
                .execute(&fx.pool)
                .await
                .expect("rename the requester");
            fx.no_call(QUIET).await;
            fx.finish().await;
        },
    )
    .await;
}

#[tokio::test]
async fn sent_private_values_are_in_the_inbox_and_never_alert() {
    isolated(
        "sent_private_values_are_in_the_inbox_and_never_alert",
        async {
            let mut fx = Fixture::start().await;
            let phone = fx.phone(&token('a')).await;
            let tab = pair(&fx.pool, Kind::Device).await;
            fx.post_to(&tab, "/api/notifications/security", &json!({"enabled":true})).await
                .assert_json(200, r#"{"enabled":true}"#);
            let (pool, bot) = (fx.pool.clone(), fx.bot);
            let sent = async |origin: &str, automatic: bool| -> String {
                let position: i64 = sqlx::query_scalar(
                    "INSERT INTO croffle.vault_activity (bot, origin, outcome, automatic, dispatched_at_ms, notice_at) \
                     VALUES ($1, $2, 'dispatched', $3, floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint, clock_timestamp()) \
                     RETURNING position",
                )
                .bind(bot)
                .bind(origin)
                .bind(automatic)
                .fetch_one(&pool)
                .await
                .expect("a sent value");
                format!("vault:{position}")
            };
            let site = "https://private.example.com";

            // What an earlier engine withheld for the phone before the upgrade.
            let mut values = vec![sent(site, true).await];
            fx.event("ai_started", "").await;
            let failed = fx.event("ai_failed", "limited").await;
            for item in [&values[0], &format!("failure:{failed}")] {
                let held = sqlx::query(
                    "INSERT INTO croffle.phone_alert_holds \
                         (device_id, web_push, generation, slot, item, category, at_ms) \
                     SELECT device_id, web_push, generation, 'item:' || $2, $2, 'important', \
                         floor(extract(epoch FROM now()) * 1000)::bigint \
                     FROM croffle.notifications WHERE device_id = $1",
                )
                .bind(phone.id)
                .bind(item)
                .execute(&fx.pool)
                .await
                .expect("a withheld alert");
                assert_eq!(held.rows_affected(), 1);
            }
            let generic = json!({
                "kind":"answer_needed", "binding":fx.binding(&phone).await,
                "session_id":"inbox", "title":"Croffle", "body":"Open your Inbox to see what’s new."
            });
            fx.watch().await;
            assert_eq!(fx.call().await.decrypt(&PREVIEW_KEY), generic);
            fx.no_call(QUIET).await;
            fx.held(0).await;

            for (origin, automatic) in [(site, true), (site, false), ("desktop", true)] {
                values.push(sent(origin, automatic).await);
            }
            fx.no_call(QUIET).await;
            let feed = support::request(
                fx.engine.addr(),
                "GET",
                "/api/inbox",
                &[&bearer(&tab.key)],
            )
            .await;
            let feed: Value = serde_json::from_str(&feed.body).expect("the Inbox");
            for value in &values {
                let mut items = feed["items"].as_array().expect("items").iter();
                assert!(items.any(|item| item["id"] == *value), "{value}");
                let live = fx.post_to(&tab, PREVIEW, &json!({"item":value})).await;
                assert_eq!(live.status, 400, "a live notice for {value}");
            }

            // Whatever waits for the user still alerts, also right after one.
            fx.event("user", "a question").await;
            fx.event("ai_started", "").await;
            sent(site, true).await;
            fx.event("ai_failed", "limited").await;
            assert_eq!(fx.call().await.decrypt(&PREVIEW_KEY), generic);
            fx.ask('1', "pending", 15).await;
            let chat = fx.session.to_string();
            assert_eq!(fx.call().await.decrypt(&PREVIEW_KEY)["session_id"], chat);
            fx.approval(fx.session, None).await;
            assert_eq!(fx.call().await.decrypt(&PREVIEW_KEY)["approval"], true);
            fx.no_call(QUIET).await;
            fx.finish().await;
        },
    )
    .await;
}

#[tokio::test]
async fn opted_in_vault_reads_follow_delivery_policy_and_do_not_replay_after_toggling() {
    isolated(
        "opted_in_vault_reads_follow_delivery_policy_and_do_not_replay_after_toggling",
        async {
            let mut fx = Fixture::short_grace().await;
            let phone = fx.phone(&token('a')).await;
            let tab = pair(&fx.pool, Kind::Device).await;
            let path = "/api/notifications/security";
            let (pool, bot) = (fx.pool.clone(), fx.bot);
            let read = async |notified: bool| -> String {
                let position: i64 = sqlx::query_scalar(
                    "INSERT INTO croffle.vault_activity (bot, origin, outcome, automatic, notice_at) \
                     VALUES ($1, $3, 'read', true, \
                         CASE WHEN $2 THEN clock_timestamp() END) RETURNING position",
                ).bind(bot).bind(notified).bind("https://private.example.com")
                    .fetch_one(&pool).await.expect("read audit");
                format!("vault:{position}")
            };
            let old = read(false).await;
            fx.watch().await;
            fx.post_to(&tab, path, &json!({"enabled":true})).await
                .assert_json(200, r#"{"enabled":true}"#);
            fx.no_call(QUIET).await;
            assert_eq!(fx.post_to(&tab, PREVIEW, &json!({"item":old})).await.status, 400);

            let expected = json!({
                "kind":"answer_needed", "binding":fx.binding(&phone).await,
                "session_id":"inbox", "title":"Croffle", "body":"Open your Inbox to see what’s new."
            });
            fx.answer_next(StatusCode::BAD_GATEWAY);
            let current = read(true).await;
            let failed = fx.call().await;
            assert_eq!(failed.decrypt(&PREVIEW_KEY), expected);
            assert_eq!(fx.post_to(&tab, PREVIEW, &json!({"item":current})).await.status, 200);
            fx.post_to(&tab, path, &json!({"enabled":true})).await
                .assert_json(200, r#"{"enabled":true}"#);
            assert_eq!(fx.post_to(&tab, PREVIEW, &json!({"item":current})).await.status, 200);
            fx.post_to(&tab, path, &json!({"enabled":false})).await
                .assert_json(200, r#"{"enabled":false}"#);
            fx.no_retry(&failed).await;
            fx.post_to(&tab, path, &json!({"enabled":true})).await
                .assert_json(200, r#"{"enabled":true}"#);
            fx.no_call(NO_RETRY).await;
            assert_eq!(fx.post_to(&tab, PREVIEW, &json!({"item":current})).await.status, 400);

            fx.post_to(&phone, "/api/inbox/alerts", &json!({"important":false})).await;
            read(true).await;
            fx.no_call(QUIET).await;
            fx.post_to(&phone, "/api/inbox/alerts", &json!({"important":true})).await;
            read(true).await;
            assert_eq!(fx.call().await.decrypt(&PREVIEW_KEY), expected);
            fx.finish().await;
        },
    ).await;
}

#[tokio::test]
async fn room_mentions_are_important_but_direct_messages_follow_reply_settings() {
    isolated(
        "room_mentions_are_important_but_direct_messages_follow_reply_settings",
        async {
            let fx = Engine::start().await;
            let tab = pair(&fx.pool, Kind::Device).await;
            let me: String = sqlx::query_scalar("SELECT id FROM croffle.users WHERE is_primary")
                .fetch_one(&fx.pool)
                .await
                .expect("owner");
            let room = "a".repeat(32);
            let peer = "b".repeat(32);
            let direct = "c".repeat(32);
            let mention = "d".repeat(32);
            let message = |id: &str, text: &str| {
                json!({"kind":"message","author":peer,"via_bot":false,"id":id,"text":text})
            };
            let timeline = json!({
                "id":room,"title":"Private room","status":"active","host":me,
                "members":[{"id":me,"name":"Owner"},{"id":peer,"name":"Friend"}],
                "messages":[message(&direct, PRIVATE_REPLY),message(&mention, "@owner please look")]
            });
            sqlx::query("INSERT INTO croffle.people_rooms (id, me, timeline) VALUES ($1, $2, $3)")
                .bind(&room)
                .bind(me)
                .bind(timeline)
                .execute(&fx.pool)
                .await
                .expect("direct room");
            let preview = async |id: &str| {
                fx.post_to(&tab, PREVIEW, &json!({"item":format!("room:{room}:{id}")})).await
            };
            assert_eq!(preview(&direct).await.status, 400);
            let alert = live_alert(preview(&mention).await);
            assert_eq!(alert["session_id"], "inbox");
            assert_eq!(alert["body"], "Open your Inbox to see what’s new.");
            let key = format!("room:{room}");
            fx.alerts(&tab, json!({"chat":key,"mode":"muted"})).await;
            assert_eq!(preview(&mention).await.status, 400);
            fx.alerts(&tab, json!({"chat":key,"mode":"always"})).await;
            assert_eq!(live_alert(preview(&direct).await), alert);
            fx.alerts(&tab, json!({"tab":"tab","view":key})).await;
            assert_eq!(preview(&direct).await.status, 400);
            assert_eq!(preview(&mention).await.status, 400);
            fx.finish().await;
        },
    )
    .await;
}

/// A group chat of the owner with a friend, as this engine keeps it, once
/// posts are read from the log.
struct Group {
    pool: PgPool,
    state: AppState,
    id: String,
    me: String,
    friend: String,
}

impl Group {
    /// With one post from before the owner joined and one from before the
    /// switch. The owner has bot 7, the friend bot 9.
    async fn start(fx: &Engine) -> Self {
        let me: String = sqlx::query_scalar("SELECT id FROM croffle.users WHERE is_primary")
            .fetch_one(&fx.pool)
            .await
            .expect("owner");
        let group = Self {
            pool: fx.pool.clone(),
            state: fx.state.clone(),
            id: "a".repeat(32),
            me,
            friend: "b".repeat(32),
        };
        let seat = |id: &str, bot: i64, joined: i64| {
            json!({"id":id, "name":"Someone", "joined_after":joined,
                   "bots":[{"id":bot, "name":"Guide", "role":"Assistant"}]})
        };
        let timeline = json!({
            "id":group.id, "title":"Private room", "status":"active", "host":group.me,
            "members":[seat(&group.me, 7, 1), seat(&group.friend, 9, 0)],
            "messages":[group.message('0', &group.friend, &json!({"text":"@owner before you"})),
                        group.message('1', &group.friend, &json!({"text":"@owner before the log"}))]
        });
        sqlx::query(
            "INSERT INTO croffle.people_rooms (id, me, timeline, sent_at, local_version, local_policy) \
             VALUES ($1, $2, $3, '{0, 1}', 1, 0)",
        )
        .bind(&group.id)
        .bind(&group.me)
        .bind(timeline)
        .execute(&group.pool)
        .await
        .expect("room");
        group.copy().await;
        group
    }

    async fn copy(&self) {
        assert_eq!(people::log::settle(&self.state).await, Ok(true));
    }

    /// Post `digit` by `author`, a plain message but for what `other` says.
    fn message(&self, digit: char, author: &str, other: &Value) -> Value {
        let mut message = json!({"id":digit.to_string().repeat(32), "author":author,
            "kind":"message", "target":null, "reply_to":null, "text":PRIVATE_REPLY, "via_bot":false});
        let fields = message.as_object_mut().expect("message");
        fields.extend(other.as_object().expect("fields").clone());
        message
    }

    /// Adds `messages`, which arrive now, and returns the cursor of the first.
    async fn arrive(&self, messages: &[Value]) -> i64 {
        let count: i32 = sqlx::query_scalar(
            "UPDATE croffle.people_rooms SET \
                 timeline = jsonb_set(timeline, '{messages}', timeline->'messages' || $2), \
                 sent_at = sent_at || array_fill( \
                     floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint, \
                     ARRAY[jsonb_array_length($2)]), \
                 local_version = local_version + 1 \
             WHERE id = $1 RETURNING cardinality(sent_at)",
        )
        .bind(&self.id)
        .bind(json!(messages))
        .fetch_one(&self.pool)
        .await
        .expect("add posts");
        self.copy().await;
        let first = usize::try_from(count).expect("count") - messages.len() + 1;
        self.cursor(first).await
    }

    async fn cursor(&self, seq: usize) -> i64 {
        sqlx::query_scalar(
            "SELECT e.cursor FROM croffle.chat_events e \
             JOIN croffle.chat_sessions s ON s.id = e.session_id AND s.room = $1 \
             WHERE e.room_seq = $2",
        )
        .bind(&self.id)
        .bind(i64::try_from(seq).expect("seq"))
        .fetch_one(&self.pool)
        .await
        .expect("entry")
    }

    async fn session(&self) -> i64 {
        sqlx::query_scalar("SELECT id FROM croffle.chat_sessions WHERE room = $1")
            .bind(&self.id)
            .fetch_one(&self.pool)
            .await
            .expect("chat")
    }
}

#[tokio::test]
async fn a_post_alerts_for_its_most_important_reason_and_only_if_it_is_news() {
    isolated(
        "a_post_alerts_for_its_most_important_reason_and_only_if_it_is_news",
        async {
            let fx = Engine::start().await;
            let group = Group::start(&fx).await;
            let (me, friend) = (group.me.as_str(), group.friend.as_str());
            let tab = pair(&fx.pool, Kind::Device).await;
            let id = |digit: char| digit.to_string().repeat(32);
            let shows = async |cursor: i64| fx.preview(&tab, cursor).await.status == 200;
            assert!(
                !shows(group.cursor(1).await).await,
                "from before the owner joined"
            );
            assert!(
                !shows(group.cursor(2).await).await,
                "from before the switch"
            );

            let bot = |text: &str| json!({"via_bot":true, "author_bot":9, "text":text});
            let step = |kind: &str, to: char, mut other: Value| {
                other["kind"] = json!(kind);
                other["reply_to"] = json!(id(to));
                other
            };
            // The device gets no category, and posts are none.
            fx.alerts(&tab, json!({"important":false})).await;
            for (what, author, digit, other, news) in [
                ("a post", friend, '2', json!({}), true),
                ("one's own", me, '3', json!({}), false),
                (
                    "a mention",
                    friend,
                    '4',
                    json!({"text":"look, @owner!"}),
                    true,
                ),
                ("a friend's bot", friend, '5', bot("Hello"), true),
                (
                    "one's own bot",
                    me,
                    '6',
                    json!({"via_bot":true, "author_bot":7}),
                    false,
                ),
                (
                    "one's question",
                    me,
                    '7',
                    json!({"target":friend, "target_bot":9}),
                    false,
                ),
                (
                    "its offer",
                    friend,
                    '8',
                    step("offer", '7', bot("Ask?")),
                    true,
                ),
                (
                    "one's confirmation",
                    me,
                    '9',
                    step("confirm", '8', json!({})),
                    false,
                ),
                (
                    "an answer",
                    friend,
                    'a',
                    step("reply", '9', json!({})),
                    true,
                ),
                (
                    "a friend's question",
                    friend,
                    'b',
                    json!({"target":me, "target_bot":7}),
                    true,
                ),
                (
                    "one's bot's offer",
                    me,
                    'c',
                    step("offer", 'b', json!({"via_bot":true, "author_bot":7})),
                    true,
                ),
                (
                    "a confirmation",
                    friend,
                    'd',
                    step("confirm", 'c', json!({"text":"@owner"})),
                    false,
                ),
                (
                    "a refusal",
                    friend,
                    'e',
                    step("cancel", 'c', json!({})),
                    false,
                ),
                (
                    "a new name",
                    friend,
                    'f',
                    json!({"kind":"note", "text":r#"{"from":"Private room","to":"@owner"}"#}),
                    false,
                ),
            ] {
                let cursor = group.arrive(&[group.message(digit, author, &other)]).await;
                assert_eq!(shows(cursor).await, news, "{what}");
            }

            // What changes a post: the first reaction of each person tells the
            // author of the post, and nobody else hears of anything.
            fx.alerts(&tab, json!({"replies":true})).await;
            for (what, author, n, other, news) in [
                (
                    "an edit",
                    friend,
                    1,
                    json!({"kind":"edit", "of":id('2')}),
                    false,
                ),
                (
                    "a reaction to one's post",
                    friend,
                    2,
                    json!({"kind":"react", "of":id('3'), "emoji":"👍", "on":true, "text":""}),
                    true,
                ),
                (
                    "taking it back",
                    friend,
                    3,
                    json!({"kind":"react", "of":id('3'), "emoji":"👍", "on":false, "text":""}),
                    false,
                ),
                (
                    "another by the same person",
                    friend,
                    4,
                    json!({"kind":"react", "of":id('3'), "emoji":"🎉", "on":true, "text":""}),
                    false,
                ),
                (
                    "a reaction to a friend's post",
                    me,
                    5,
                    json!({"kind":"react", "of":id('2'), "emoji":"👍", "on":true, "text":""}),
                    false,
                ),
                (
                    "a deletion",
                    friend,
                    6,
                    json!({"kind":"delete", "of":id('5'), "text":""}),
                    false,
                ),
            ] {
                let mut message = group.message('0', author, &other);
                message["id"] = json!(format!("{n:032x}"));
                let cursor = group.arrive(&[message]).await;
                assert_eq!(shows(cursor).await, news, "{what}");
            }

            // One message to two bots.
            let to = |digit: char, bot: i64| {
                let other = json!({"target":friend, "target_bot":bot, "batch":id('0')});
                let mut message = group.message('0', friend, &other);
                message["id"] = json!(format!("{digit}{}", "0".repeat(31)));
                message
            };
            let both = group.arrive(&[to('1', 9), to('2', 10)]).await;
            fx.alerts(&tab, json!({"replies":true})).await;
            assert!(shows(both).await);
            let second: i64 = sqlx::query_scalar(
                "SELECT min(cursor) FROM croffle.chat_events WHERE kind = 'post' AND cursor > $1",
            )
            .bind(both)
            .fetch_one(&fx.pool)
            .await
            .expect("the second entry");
            assert!(!shows(second).await);

            // What the user set for the chat, and what they look at.
            let post = group.cursor(3).await;
            let mention = group.cursor(5).await;
            let chat = format!("room:{}", group.id);
            let session = group.session().await;
            let alert = live_alert(fx.preview(&tab, mention).await);
            assert_eq!(alert["session_id"], session.to_string());
            assert_eq!(alert["kind"], "answer_needed");
            assert_eq!(alert["title"], "Croffle");
            assert_eq!(alert["body"], "Open the chat to see what’s new.");
            fx.alerts(&tab, json!({"chat":chat, "mode":"muted"})).await;
            assert!(!shows(post).await);
            assert!(!shows(mention).await, "muted is for mentions too");
            fx.alerts(&tab, json!({"replies":false})).await;
            fx.alerts(&tab, json!({"chat":chat, "mode":"always"})).await;
            assert!(shows(post).await);
            fx.alerts(&tab, json!({"chat":chat, "mode":"default"}))
                .await;
            fx.alerts(&tab, json!({"tab":"one", "view":chat})).await;
            assert!(!shows(mention).await, "it is on the screen");
            let other = pair(&fx.pool, Kind::Device).await;
            assert_eq!(
                fx.preview(&other, mention).await.status,
                200,
                "but not there"
            );
            fx.alerts(&tab, json!({"tab":"one", "view":null})).await;
            fx.alerts(&tab, json!({"replies":true})).await;
            sqlx::query("UPDATE croffle.chat_sessions SET hidden = true WHERE id = $1")
                .bind(session)
                .execute(&fx.pool)
                .await
                .expect("hide");
            assert!(!shows(post).await);
            assert!(shows(mention).await);

            // The Inbox lists what asks for the user, and nothing alerts twice.
            // An offer is there until it is answered, as the one above was.
            let (question, offer) = (
                format!("3{}", "0".repeat(31)),
                format!("4{}", "0".repeat(31)),
            );
            let asks = json!({"id":question, "target":friend, "target_bot":9});
            let offers = json!({"id":offer, "kind":"offer", "reply_to":question,
                                "via_bot":true, "author_bot":9});
            group
                .arrive(&[
                    group.message('3', me, &asks),
                    group.message('4', friend, &offers),
                ])
                .await;
            // A friend's bot that chose to say nothing is no news anywhere, nor
            // does it take the place of the answer before it in the Inbox.
            let (thanks, silent) = (
                format!("5{}", "0".repeat(31)),
                format!("6{}", "0".repeat(31)),
            );
            let asks = json!({"id":thanks, "target":friend, "target_bot":9});
            let says = json!({"id":silent, "kind":"reply", "reply_to":thanks,
                              "via_bot":true, "author_bot":9, "text":"(no reply)"});
            group.arrive(&[group.message('5', me, &asks)]).await;
            let silence = group.arrive(&[group.message('6', friend, &says)]).await;
            let inbox =
                support::request(fx.engine.addr(), "GET", "/api/inbox", &[&bearer(&tab.key)]).await;
            assert_eq!(inbox.status, 200, "{}", inbox.body);
            let listed = |post: &str| inbox.body.contains(&format!("room:{}:{post}", group.id));
            assert!(listed(&offer));
            assert!(!listed(&silent));
            for digit in ['4', 'a'] {
                assert!(listed(&id(digit)), "{digit}");
            }
            for digit in ['2', '5', '8', 'b', 'f'] {
                assert!(!listed(&id(digit)), "{digit}");
            }
            let item = json!({"item":format!("room:{}:{}", group.id, id('4'))});
            assert_eq!(fx.post_to(&tab, PREVIEW, &item).await.status, 400);

            // In a private chat with a friend's bot, its answers are replies.
            sqlx::query("UPDATE croffle.chat_sessions SET hidden = false WHERE id = $1")
                .bind(session)
                .execute(&fx.pool)
                .await
                .expect("show");
            let answer = group.cursor(11).await;
            assert!(shows(answer).await);
            assert!(!shows(silence).await);
            fx.alerts(&tab, json!({"replies":false})).await;
            assert!(shows(answer).await);
            for private in ["true", "false"] {
                sqlx::query(
                    "UPDATE croffle.people_rooms \
                     SET timeline = jsonb_set(timeline, '{direct}', $2::jsonb) WHERE id = $1",
                )
                .bind(&group.id)
                .bind(private)
                .execute(&fx.pool)
                .await
                .expect("another kind of chat");
                assert_eq!(shows(answer).await, private == "false");
                fx.alerts(&tab, json!({"replies":true})).await;
                assert!(shows(answer).await);
                fx.alerts(&tab, json!({"replies":false})).await;
            }

            fx.alerts(&tab, json!({"important":true})).await;
            people::log::set_in_log(&fx.pool, false).await.expect("off");
            assert!(!shows(mention).await);
            assert_eq!(fx.post_to(&tab, PREVIEW, &item).await.status, 200);
            fx.finish().await;
        },
    )
    .await;
}

#[tokio::test]
async fn posts_are_pushed_once_in_the_language_of_the_phone_without_their_text() {
    isolated(
        "posts_are_pushed_once_in_the_language_of_the_phone_without_their_text",
        async {
            let mut fx = Fixture::short_grace().await;
            let group = Group::start(&fx).await;
            let phone = fx.phone(&token('a')).await;
            fx.alerts(&phone, json!({"language":"ko"})).await;
            fx.watch().await;
            fx.no_call(QUIET).await;
            let friend = &group.friend;
            // Two in one step of the log, one of them also for the Inbox, and
            // a reply of a bot between them and the next.
            let mention = json!({"text":"look, @owner"});
            group
                .arrive(&[
                    group.message('2', friend, &json!({})),
                    group.message('3', friend, &mention),
                    group.message('4', &group.me, &json!({})),
                ])
                .await;
            let session = group.session().await.to_string();
            for _ in 0..2 {
                let call = fx.call().await;
                assert_eq!(call.kind, "answer_needed");
                let alert = call.decrypt(&PREVIEW_KEY);
                assert_eq!(alert["session_id"], session);
                assert_eq!(alert["title"], "Croffle");
                assert_eq!(alert["body"], "채팅에서 새 소식을 확인해 주세요.");
            }
            fx.no_call(QUIET).await;
            fx.reply().await;
            assert_eq!(fx.call().await.kind, "reply_finished");
            group
                .arrive(&[group.message('5', friend, &json!({}))])
                .await;
            assert_eq!(fx.call().await.kind, "answer_needed");
            // By default, and once the computer is no longer in use.
            fx.alerts(&phone, json!({"replies":false})).await;
            let computer = fx.computer().await;
            fx.alerts(&computer, json!({"replies":false})).await;
            group
                .arrive(&[group.message('7', friend, &json!({}))])
                .await;
            fx.held(1).await;
            fx.idle(&computer).await;
            assert_eq!(fx.call().await.kind, "answer_needed");
            fx.alerts(
                &phone,
                json!({"chat":format!("room:{}", group.id), "mode":"muted"}),
            )
            .await;
            group.arrive(&[group.message('6', friend, &mention)]).await;
            fx.no_call(QUIET).await;
            fx.alerts(
                &phone,
                json!({"chat":format!("room:{}", group.id), "mode":"always"}),
            )
            .await;
            // What was no news in the log is none for the Inbox either, also
            // when that changes while it is read: the watch waits for the
            // Inbox, having read that rooms are in the log.
            let mut change = fx.pool.begin().await.expect("transaction");
            sqlx::query("LOCK TABLE croffle.inbox_version IN ACCESS EXCLUSIVE MODE")
                .execute(&mut *change)
                .await
                .expect("hold the Inbox");
            support::blocks(&fx.pool, &mut change).await;
            let off = sqlx::query(
                "UPDATE croffle.settings SET value = 'false' WHERE key = 'rooms.in_log'",
            )
            .execute(&mut *change)
            .await
            .expect("off");
            assert_eq!(off.rows_affected(), 1);
            change.commit().await.expect("release");
            fx.no_call(QUIET).await;
            fx.finish().await;
        },
    )
    .await;
}

#[tokio::test]
async fn apple_previews_are_sealed_afresh_on_retry() {
    isolated("apple_previews_are_sealed_afresh_on_retry", async {
        let mut fx = Fixture::start().await;
        let phone = pair(&fx.pool, Kind::Device).await;
        let binding = fx.binding(&phone).await;
        let key = hex::encode(PREVIEW_KEY);
        let registration = json!({"send_token":longest(), "preview_key":key});
        fx.alerts(&phone, json!({"replies":true})).await;
        fx.post(&phone, &registration)
            .await
            .assert_json(200, &fx.status(true));
        let first = sealed();
        assert_eq!(first.len(), 1);
        let row: String =
            sqlx::query_scalar("SELECT to_jsonb(n)::text FROM croffle.notifications n")
                .fetch_one(&fx.pool)
                .await
                .expect("registration metadata");
        assert!(!row.contains(&key) && !row.contains("preview_key"));
        for secret in [key.as_bytes(), PREVIEW_KEY.as_slice()] {
            assert!(
                !first[0]
                    .windows(secret.len())
                    .any(|window| window == secret)
            );
        }
        fx.post(&phone, &registration)
            .await
            .assert_json(200, &fx.status(true));
        assert_eq!(sealed(), first, "sync keeps the generation");

        fx.watch().await;
        fx.answer_next(StatusCode::BAD_GATEWAY);
        fx.event("user", "a question").await;
        fx.event("ai_started", "").await;
        let cursor = fx.event("assistant", &format!("**{PRIVATE_REPLY}**")).await;
        let rich = fx.call().await;
        assert_eq!(rich.token, longest());
        let alert = rich.decrypt(&PREVIEW_KEY);
        assert_eq!(alert["body"], PRIVATE_REPLY);
        assert_eq!(alert["binding"], binding);
        assert_eq!(alert["session_id"], fx.session.to_string());
        assert_eq!(alert, live_alert(fx.preview(&phone, cursor).await));

        let retry = fx.call().await;
        assert_eq!(rich.id, retry.id);
        assert_ne!(rich.sealed, retry.sealed);
        assert_eq!(retry.decrypt(&PREVIEW_KEY), alert);

        // The same send token with a new key replaces the whole credential.
        let next_key = [0x39; 32];
        fx.post(
            &phone,
            &json!({"send_token":longest(),"preview_key":hex::encode(next_key)}),
        )
        .await
        .assert_json(200, &fx.status(true));
        assert_ne!(sealed(), first);
        let prompt = card("boolean", "Go on?");
        let cursor = fx.ask_with('d', "pending", 10, &prompt).await;
        let question = fx.call().await;
        assert_eq!(question.kind, "answer_needed");
        let alert = question.decrypt(&next_key);
        assert_eq!(alert["body"], "Trip · Go on?");
        assert_eq!(
            alert["question"],
            json!({"request_id":question_id('d'), "mode":"boolean"})
        );
        assert_eq!(alert, live_alert(fx.preview(&phone, cursor).await));

        // A legacy client that syncs without a key goes back to kind/id only.
        fx.replace(&phone, &longest()).await;
        fx.reply().await;
        assert_eq!(fx.call().await.sealed, None);
        // `receive` refuses any field but these, such as a request ID.
        fx.ask_with('e', "pending", 10, &prompt).await;
        let question = fx.call().await;
        assert_eq!(
            (question.kind.as_str(), question.sealed),
            ("answer_needed", None)
        );
        fx.finish().await;
    })
    .await;
}

#[tokio::test]
async fn web_push_is_https_only_and_sealed_without_an_apple_gateway() {
    isolated(
        "web_push_is_https_only_and_sealed_without_an_apple_gateway",
        async {
            let fx = Fixture::start().await;
            let browser = pair(&fx.pool, Kind::Device).await;
            let other = pair(&fx.pool, Kind::Device).await;
            let node = pair(&fx.pool, Kind::Node).await;
            let mut state = AppState::new(fx.pool.clone());
            state.notifications = Notifications::configured(outbound::client().expect("client"))
                .expect("Web Push alone");
            let proxy_key = "ab".repeat(32);
            let ingress = IngressPolicy::from_lookup(|name| {
                (name == PROXY_KEY).then(|| proxy_key.clone().into())
            })
            .expect("proxy");
            let server = TestServer::serve(http::router(state), ingress).await;
            let addr = server.addr();
            let proof = format!("X-Croffle-Proxy-Key: {proxy_key}");
            let send = async |device: &Device, body: Option<&str>| {
                let auth = bearer(&device.key);
                let headers = [
                    JSON,
                    &auth,
                    &proof,
                    "X-Forwarded-For: 127.0.0.1",
                    "X-Forwarded-Proto: https",
                ];
                match body {
                    Some(body) => {
                        support::request_with_body(addr, "POST", WEB_ROUTE, &headers, body).await
                    }
                    None => support::request(addr, "GET", WEB_ROUTE, &headers).await,
                }
            };
            let auth = bearer(&browser.key);
            support::request(addr, "GET", ROUTE, &[&auth])
                .await
                .assert_json(200, r#"{"gateway":null,"enabled":false,"test":true}"#);
            support::request(addr, "GET", WEB_ROUTE, &[&auth])
                .await
                .assert_json(200, r#"{"public_key":null,"enabled":false}"#);
            let initial = send(&browser, None).await;
            let status: Value = serde_json::from_str(&initial.body).expect("web status");
            let key = status["public_key"].as_str().expect("VAPID key");
            let bytes = URL_SAFE_NO_PAD.decode(key).expect("base64url");
            assert_eq!(bytes.len(), 65);
            assert_eq!(bytes[0], 4);
            let status = |enabled| format!(r#"{{"public_key":"{key}","enabled":{enabled}}}"#);
            initial.assert_json(200, &status(false));
            support::request_with_body(
                addr,
                "POST",
                TEST,
                &[
                    JSON,
                    &auth,
                    &proof,
                    "X-Forwarded-For: 127.0.0.1",
                    "X-Forwarded-Proto: https",
                ],
                r#"{"web":true}"#,
            )
            .await
            .assert_json(200, r#"{"result":"not_enabled"}"#);

            // The worker never runs here. Use the returned valid public point
            // as the browser key; the test never sends to a real push service.
            let body = json!({"subscription":{
                "endpoint": WEB_ENDPOINT, "keys":{"p256dh":key,"auth":WEB_AUTH}
            }})
            .to_string();
            support::request_with_body(addr, "POST", WEB_ROUTE, &[JSON, &auth], &body)
                .await
                .assert_json(403, r#"{"error":"forbidden"}"#);
            for request in [None, Some(body.as_str())] {
                send(&node, request)
                    .await
                    .assert_json(403, r#"{"error":"forbidden"}"#);
            }
            for bad in [
                "{}".to_owned(),
                r#"{"subscription":null,"device":2}"#.to_owned(),
                body.replace(WEB_AUTH, "bad"),
                body.replace(WEB_ENDPOINT, "https://127.0.0.1/private"),
                json!({"subscription":[WEB_ENDPOINT,{"p256dh":key,"auth":WEB_AUTH}]}).to_string(),
                json!({"subscription":{"endpoint":WEB_ENDPOINT,"keys":[key,WEB_AUTH]}}).to_string(),
            ] {
                send(&browser, Some(&bad))
                    .await
                    .assert_json(400, r#"{"error":"invalid"}"#);
            }
            send(&browser, Some(&body))
                .await
                .assert_json(200, &status(true));
            send(&other, None).await.assert_json(200, &status(false));
            let first = sealed();
            assert_eq!(first.len(), 1);
            let row: String =
                sqlx::query_scalar("SELECT to_jsonb(n)::text FROM croffle.notifications n")
                    .fetch_one(&fx.pool)
                    .await
                    .expect("registration metadata");
            for secret in [WEB_ENDPOINT, WEB_AUTH] {
                assert!(!row.contains(secret));
                assert!(
                    !first[0]
                        .windows(secret.len())
                        .any(|bytes| bytes == secret.as_bytes())
                );
            }
            send(&browser, Some(&body))
                .await
                .assert_json(200, &status(true));
            assert_eq!(
                sealed(),
                first,
                "an unchanged sync keeps the same generation"
            );
            let replacement = body.replace("croffle-test-endpoint", "croffle-second-endpoint");
            send(&browser, Some(&replacement))
                .await
                .assert_json(200, &status(true));
            assert_ne!(sealed(), first);

            // The Apple route neither sees nor removes this registration.
            fx.post(&browser, &json!({"send_token":null}))
                .await
                .assert_json(200, &fx.status(false));
            send(&browser, None).await.assert_json(200, &status(true));
            send(&browser, Some(r#"{"subscription":null}"#))
                .await
                .assert_json(200, &status(false));
            assert!(sealed().is_empty());

            // Lose the Web Push file before starting the watcher. Even when
            // this browser ACKs the event, delivery must notice the lost file.
            fx.alerts(&browser, json!({"replies":true})).await;
            fx.replace(&browser, &token('a')).await;
            send(&browser, Some(&body))
                .await
                .assert_json(200, &status(true));
            let generation: String =
                sqlx::query_scalar("SELECT generation FROM croffle.notifications WHERE web_push")
                    .fetch_one(&fx.pool)
                    .await
                    .expect("web generation");
            std::fs::remove_file(token_dir().join(generation)).expect("remove web file");
            fx.watch().await;
            let mut ws = fx.connect(&browser).await;
            fx.reply().await;
            tokio::select! {
                () = read(&mut ws) => {}
                result = tokio::time::timeout(CALL_WAIT, async {
                    while send(&browser, None).await.body != status(false) {
                        tokio::time::sleep(TIMING.poll).await;
                    }
                }) => result.expect("the missing Web Push registration is forgotten"),
            }
            drop(ws);
            fx.get(&browser).await.assert_json(200, &fx.status(true));

            send(&browser, Some(&body))
                .await
                .assert_json(200, &status(true));
            Auth::new(fx.pool.clone())
                .revoke(browser.id)
                .await
                .expect("revoke");
            for request in [None, Some(body.as_str())] {
                send(&browser, request)
                    .await
                    .assert_json(401, r#"{"error":"unauthorized"}"#);
            }
            let left: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.notifications")
                .fetch_one(&fx.pool)
                .await
                .expect("remaining registrations");
            assert_eq!(left, 0, "revoking a device ends both registrations");
            server.stop().await;
            fx.finish().await;
        },
    )
    .await;
}

#[tokio::test]
async fn tokens_are_sealed_and_bound_to_their_device_and_gateway() {
    isolated(
        "tokens_are_sealed_and_bound_to_their_device_and_gateway",
        async {
            let fx = Engine::start().await;
            let phone = fx.register(&token('a')).await;
            let other = pair(&fx.pool, Kind::Device).await;
            fx.get(&phone).await.assert_json(200, &fx.status(true));
            fx.get(&other).await.assert_json(200, &fx.status(false));

            let first = sealed();
            assert_eq!(first.len(), 1);
            let plain = token('a');
            assert!(
                !first[0]
                    .windows(plain.len())
                    .any(|bytes| bytes == plain.as_bytes()),
                "plaintext on disk"
            );
            let row: String =
                sqlx::query_scalar("SELECT to_jsonb(n)::text FROM croffle.notifications n")
                    .fetch_one(&fx.pool)
                    .await
                    .expect("the stored row");
            assert!(!row.contains(&plain), "plaintext in the database");

            // The same token again changes nothing; another replaces it.
            fx.replace(&phone, &plain).await;
            assert_eq!(sealed(), first);
            fx.replace(&phone, &token('b')).await;
            let second = sealed();
            assert_eq!(second.len(), 1);
            assert_ne!(second, first);

            // Another gateway never gets a token stored for this one.
            let moved = with_gateway(&fx.pool, "https://gateway.example.com", TIMING);
            let engine = TestServer::serve(http::router(moved), IngressPolicy::default()).await;
            support::request(engine.addr(), "GET", ROUTE, &[&bearer(&phone.key)])
                .await
                .assert_json(
                    200,
                    r#"{"gateway":"https://gateway.example.com","enabled":false,"test":true}"#,
                );
            engine.stop().await;

            for _ in 0..2 {
                fx.post(&phone, &json!({ "send_token": null }))
                    .await
                    .assert_json(200, &fx.status(false));
                assert!(sealed().is_empty(), "the token is deleted");
            }
            fx.finish().await;
        },
    )
    .await;
}

#[tokio::test]
async fn the_longest_token_is_kept_and_sent_whole() {
    isolated("the_longest_token_is_kept_and_sent_whole", async {
        let mut fx = Fixture::start().await;
        fx.register(&longest()).await;
        fx.watch().await;
        fx.reply().await;
        let call = fx.call().await;
        assert_eq!(call.token, longest());
        assert_eq!(call.sealed, None);
        fx.finish().await;
    })
    .await;
}

/// Tokens of the earlier format mean nothing to the gateway any more. The
/// upgrade forgets them, so the app finds its device without one and
/// registers it again.
#[tokio::test]
async fn an_upgrade_drops_tokens_of_the_earlier_format() {
    isolated("an_upgrade_drops_tokens_of_the_earlier_format", async {
        const GATEWAY: &str = "https://gateway.example.com";
        let db = TestDb::create().await;
        let pool = db.pool().await;
        db::migrator()
            .run_to(EARLIER_TOKENS, pool.raw())
            .await
            .expect("migrate to before the current tokens");
        let phone = legacy_device(&pool, 0xad).await;
        sqlx::query(
            "INSERT INTO croffle.notifications (device_id, gateway, generation) \
             VALUES ($1, $2, $3)",
        )
        .bind(phone.id)
        .bind(GATEWAY)
        .bind("1".repeat(64))
        .execute(&pool)
        .await
        .expect("store a registration");

        db::migrate(&pool).await.expect("migrate test database");
        secrets::initialize(&pool).await.expect("engine keys");
        let state = with_gateway(&pool, GATEWAY, TIMING);
        let engine = TestServer::serve(http::router(state), IngressPolicy::default()).await;
        let auth = bearer(&phone.key);
        let migrated = support::request(engine.addr(), "GET", BINDING, &[&auth]).await;
        let value: Value = serde_json::from_str(&migrated.body).expect("existing pairing");
        assert_eq!(value["binding"].as_str().expect("new binding").len(), 32);
        support::request(engine.addr(), "GET", ROUTE, &[&auth])
            .await
            .assert_json(
                200,
                r#"{"gateway":"https://gateway.example.com","enabled":false,"test":true}"#,
            );
        let body = json!({ "send_token": token('a') }).to_string();
        support::request_with_body(engine.addr(), "POST", ROUTE, &[JSON, &auth], &body)
            .await
            .assert_json(
                200,
                r#"{"gateway":"https://gateway.example.com","enabled":true,"test":true}"#,
            );

        engine.stop().await;
        pool.close().await;
        db.drop_database().await;
    })
    .await;
}

#[tokio::test]
async fn only_new_finished_replies_notify() {
    isolated("only_new_finished_replies_notify", async {
        let mut fx = Fixture::start().await;
        let phone = fx.register(&token('a')).await;
        // Finished before the engine started: never sent.
        fx.reply().await;
        fx.watch().await;

        // A retained account picker event is neither an alert nor a live preview.
        let cursor = fx
            .event_in(0, 0, "settings_changed", "integration_choices")
            .await;
        fx.preview(&phone, cursor)
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);

        // No finished reply that a device may see.
        fx.event("user", "question").await;
        fx.event("ai_started", "").await;
        fx.event("ai_delta", "partial").await;
        fx.event("assistant_part", "first part").await;
        fx.event("approval_requested", "/run true").await;
        fx.event("ai_cancelled", "").await;
        let internal = fx.event("bot_message", "internal").await;
        fx.event("ai_started", &internal.to_string()).await;
        fx.event("ai_failed", "unavailable").await;
        fx.event("ai_started", "").await;
        fx.event("assistant", "").await;
        let channel: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.sessions (bot_id, is_primary, title, channel_only) \
             VALUES ($1, false, 'Room', true) RETURNING id",
        )
        .bind(fx.bot)
        .fetch_one(&fx.pool)
        .await
        .expect("add a channel's session");
        fx.event_in(channel, fx.bot, "ai_started", "").await;
        fx.event_in(channel, fx.bot, "assistant", "to the channel")
            .await;
        // A notice of another chat and the turn it woke.
        let notice = fx.event("notice", "fact").await;
        fx.event("ai_started", &notice.to_string()).await;
        fx.event("assistant", "noted").await;
        // Work for another bot, answered while a group member answers the
        // user in the same chat: only the member's reply counts.
        let brief = fx.event("assignment", "brief").await;
        fx.event("ai_started", &brief.to_string()).await;
        let member = fx.bot + 1;
        let asked = fx.event("user", "question").await;
        fx.event_in(fx.session, member, "ai_started", &asked.to_string())
            .await;
        fx.event("assistant", "delegated work").await;
        fx.event_in(fx.session, member, "assistant", "member's answer")
            .await;
        let first = fx.call().await;
        assert_eq!(first.token, token('a'));
        assert_eq!(first.kind, "reply_finished");
        fx.no_call(QUIET).await;

        // A reply in parts is one reply.
        fx.event("ai_started", "").await;
        fx.event("assistant_part", "first part ").await;
        fx.event("assistant", "and the rest").await;
        let second = fx.call().await;
        assert_eq!(second.token, token('a'));
        assert_ne!(second.id, first.id);
        fx.no_call(QUIET).await;
        fx.finish().await;
    })
    .await;
}

/// A reply without text is one only when its own bot showed images in that
/// same turn.
#[tokio::test]
async fn a_reply_of_only_images_notifies() {
    isolated("a_reply_of_only_images_notifies", async {
        let mut fx = Fixture::start().await;
        fx.register(&token('a')).await;
        fx.watch().await;

        fx.event("user", "draw a cat").await;
        fx.event("ai_started", "").await;
        fx.gallery(fx.bot).await;
        fx.no_call(QUIET).await;
        fx.event("assistant", "").await;
        let first = fx.call().await;

        // The images belong to the turn before this one.
        fx.event("ai_started", "").await;
        fx.event("assistant", "").await;
        // These are another bot's, whose turn runs at the same time.
        let member = fx.bot + 1;
        fx.event("ai_started", "").await;
        fx.event_in(fx.session, member, "ai_started", "").await;
        fx.gallery(fx.bot).await;
        fx.event_in(fx.session, member, "assistant", "").await;
        fx.no_call(QUIET).await;
        fx.event("assistant", "").await;
        assert_ne!(fx.call().await.id, first.id);
        fx.no_call(QUIET).await;
        fx.finish().await;
    })
    .await;
}

#[tokio::test]
async fn a_device_that_received_the_reply_gets_no_notification() {
    isolated(
        "a_device_that_received_the_reply_gets_no_notification",
        async {
            let mut fx = Fixture::start().await;
            let phone = fx.register(&token('a')).await;
            fx.register(&token('b')).await;
            fx.watch().await;
            let mut ws = fx.connect(&phone).await;

            // Its own stream counts, not that another device is connected.
            fx.reply().await;
            tokio::select! {
                () = read(&mut ws) => {}
                () = async {
                    assert_eq!(fx.call().await.token, token('b'));
                    fx.no_call(QUIET).await;
                } => {}
            }

            // A suspended app's connection stays open but answers nothing.
            fx.reply().await;
            assert_eq!(fx.tokens(2).await, [token('a'), token('b')]);
            drop(ws);

            // Coming back with the reply ends the retries for it.
            fx.answer_next(StatusCode::SERVICE_UNAVAILABLE);
            fx.answer_next(StatusCode::SERVICE_UNAVAILABLE);
            fx.reply().await;
            assert_eq!(fx.tokens(2).await, [token('a'), token('b')]);
            let mut ws = fx.connect(&phone).await;
            tokio::select! {
                () = read(&mut ws) => {}
                () = async {
                    assert_eq!(fx.call().await.token, token('b'));
                    fx.no_call(NO_RETRY).await;
                } => {}
            }
            fx.finish().await;
        },
    )
    .await;
}

#[tokio::test]
async fn retries_keep_the_id_and_end_with_the_registration() {
    isolated("retries_keep_the_id_and_end_with_the_registration", async {
        let mut fx = Fixture::short_grace().await;
        let phone = fx.register(&token('a')).await;
        fx.watch().await;

        fx.answer_next(StatusCode::BAD_GATEWAY);
        fx.reply().await;
        let failed = fx.call().await;
        assert_eq!(fx.call().await, failed, "the same ID and token again");

        // A refusal is final for this reply, not for the registration.
        fx.answer_next(StatusCode::FORBIDDEN);
        fx.reply().await;
        assert_ne!(fx.call().await.id, failed.id);
        fx.get(&phone).await.assert_json(200, &fx.status(true));

        // Another token ends the retries with the earlier one.
        fx.answer_next(StatusCode::TOO_MANY_REQUESTS);
        fx.reply().await;
        assert_eq!(fx.call().await.token, token('a'));
        fx.replace(&phone, &token('b')).await;
        fx.no_call(NO_RETRY).await;

        // A token the gateway does not take, or no longer, is removed; the
        // device can hand over another.
        for (refused, status, next) in [
            ('b', StatusCode::UNAUTHORIZED, 'a'),
            ('a', StatusCode::GONE, 'c'),
        ] {
            fx.answer_next(status);
            fx.reply().await;
            assert_eq!(fx.call().await.token, token(refused));
            let deadline = tokio::time::Instant::now() + CALL_WAIT;
            while fx.get(&phone).await.body != fx.status(false) {
                assert!(tokio::time::Instant::now() < deadline, "still enabled");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            fx.replace(&phone, &token(next)).await;
        }

        // Revoking the device ends its retries and every later one.
        fx.answer_next(StatusCode::SERVICE_UNAVAILABLE);
        fx.reply().await;
        let failed = fx.call().await;
        assert_eq!(failed.token, token('c'));
        let auth = Auth::new(fx.pool.clone());
        auth.revoke(phone.id).await.expect("revoke");
        fx.no_retry(&failed).await;
        fx.reply().await;
        fx.no_call(QUIET).await;
        let left: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.notifications")
            .fetch_one(&fx.pool)
            .await
            .expect("count registrations");
        assert_eq!(left, 0);
        fx.finish().await;
    })
    .await;
}

#[tokio::test]
async fn questions_notify_only_while_they_wait_for_an_answer() {
    isolated(
        "questions_notify_only_while_they_wait_for_an_answer",
        async {
            let mut fx = Fixture::short_grace().await;
            let phone = fx.register(&token('a')).await;
            // Paired, but notifications were never turned on for it.
            pair(&fx.pool, Kind::Device).await;
            // Asked before the engine started: never sent.
            fx.ask('0', "pending", 15).await;
            fx.watch().await;

            // Closed, or past its deadline, before it could be sent.
            fx.ask('1', "answered", 15).await;
            fx.ask('2', "cancelled", 15).await;
            fx.ask('3', "pending", -1).await;
            fx.no_call(QUIET).await;

            // Tried again with the same ID while nobody has answered.
            fx.answer_next(StatusCode::BAD_GATEWAY);
            fx.ask('4', "pending", 15).await;
            let first = fx.call().await;
            assert_eq!(first.kind, "answer_needed");
            assert_eq!(first.token, token('a'));
            assert_eq!(fx.call().await, first, "the same notification again");

            // An answer, from whatever device, ends the retries.
            fx.answer_next(StatusCode::SERVICE_UNAVAILABLE);
            fx.ask('5', "pending", 15).await;
            let second = fx.call().await;
            assert_ne!(second.id, first.id);
            fx.resolve('5').await;
            fx.no_retry(&second).await;

            // A gateway that does not know the kind keeps the registration.
            fx.answer_next(StatusCode::BAD_REQUEST);
            fx.ask('6', "pending", 15).await;
            assert_eq!(fx.call().await.kind, "answer_needed");
            fx.no_call(NO_RETRY).await;
            fx.get(&phone).await.assert_json(200, &fx.status(true));
            fx.reply().await;
            assert_eq!(fx.call().await.kind, "reply_finished");
            fx.finish().await;
        },
    )
    .await;
}

/// A hidden chat is quiet about its replies, not about what waits for the
/// user or went wrong, work of another bot included.
#[tokio::test]
async fn a_hidden_chat_alerts_only_when_it_needs_the_user() {
    isolated("a_hidden_chat_alerts_only_when_it_needs_the_user", async {
        let mut fx = Fixture::start().await;
        let phone = fx.register(&token('a')).await;
        sqlx::query("UPDATE croffle.sessions SET hidden = true WHERE id = $1")
            .bind(fx.session)
            .execute(&fx.pool)
            .await
            .expect("hide the chat");
        fx.watch().await;
        fx.event("user", "question").await;
        fx.event("ai_started", "").await;
        let reply = fx.event("assistant", "answer").await;
        fx.no_call(QUIET).await;
        fx.preview(&phone, reply)
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
        // A scheduled prompt goes on unseen, a reminder is there to be told,
        // to a device that wants alerts of either.
        fx.alerts(&phone, json!({"scheduled":true})).await;
        for (kind, told) in [("scheduled", false), ("check_back", true)] {
            let cause = fx.event(kind, "Stand up").await;
            fx.event("ai_started", &cause.to_string()).await;
            fx.event("assistant", "Time to stand up").await;
            if told {
                assert_eq!(fx.call().await.kind, "reply_finished");
            } else {
                fx.no_call(QUIET).await;
            }
        }

        fx.ask('1', "pending", 15).await;
        assert_eq!(fx.call().await.kind, "answer_needed");
        fx.resolve('1').await;
        let turn = fx.turn(fx.session, "").await;
        fx.approval(fx.session, Some(turn)).await;
        let asked = fx.call().await;
        assert_eq!(asked.kind, "answer_needed");
        let brief = fx.event("bot_message", "brief").await;
        fx.event("ai_started", &brief.to_string()).await;
        fx.event("ai_failed", "unavailable").await;
        let failed = fx.call().await;
        assert_eq!(failed.kind, "answer_needed");
        assert_ne!(failed.id, asked.id);
        fx.finish().await;
    })
    .await;
}

/// Any turn may wait for an answer, and only a device can give it. One of a
/// channel's session names neither that chat nor what is asked.
#[tokio::test]
async fn questions_of_any_turn_notify() {
    isolated("questions_of_any_turn_notify", async {
        let mut fx = Fixture::short_grace().await;
        let phone = pair(&fx.pool, Kind::Device).await;
        let binding = fx.binding(&phone).await;
        fx.post(
            &phone,
            &json!({"send_token":token('a'), "preview_key":hex::encode(PREVIEW_KEY)}),
        )
        .await
        .assert_json(200, &fx.status(true));
        let bot: String = sqlx::query_scalar("SELECT name FROM croffle.bots WHERE id = $1")
            .bind(fx.bot)
            .fetch_one(&fx.pool)
            .await
            .expect("bot name");
        let title = format!("{bot} · Answer needed");
        fx.watch().await;

        for (digit, cause) in [
            ('1', "assignment"),
            ('2', "bot_message"),
            ('3', "notice"),
            ('4', "scheduled"),
        ] {
            let cause = fx.event(cause, "internal").await;
            let turn = fx.turn(fx.session, &cause.to_string()).await;
            let prompt = card("text", "Which city?");
            fx.ask_in((fx.session, turn), digit, ("pending", 15), &prompt)
                .await;
            assert_eq!(
                fx.call().await.decrypt(&PREVIEW_KEY),
                json!({
                    "kind":"answer_needed", "session_id":fx.session.to_string(),
                    "binding":binding, "title":title, "body":"Trip · Which city?",
                    "question":{"request_id":question_id(digit), "mode":"text"}
                })
            );
            if digit != '4' {
                fx.event("assistant", "for another bot").await;
                fx.no_call(QUIET).await;
            }
        }

        let channel = fx.channel().await;
        let turn = fx.turn(channel, "").await;
        let prompt = card("text", PRIVATE_REPLY);
        let cursor = fx
            .ask_in((channel, turn), '5', ("pending", 15), &prompt)
            .await;
        let hidden = json!({
            "kind":"answer_needed", "session_id":"0", "binding":binding, "title":title,
            "body":"Open Croffle to answer this question."
        });
        assert_eq!(fx.call().await.decrypt(&PREVIEW_KEY), hidden);
        assert_eq!(live_alert(fx.preview(&phone, cursor).await), hidden);
        fx.resolve('5').await;
        fx.preview(&phone, cursor)
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
        fx.finish().await;
    })
    .await;
}

#[tokio::test]
async fn a_device_that_received_the_question_gets_no_notification() {
    isolated(
        "a_device_that_received_the_question_gets_no_notification",
        async {
            let mut fx = Fixture::start().await;
            let phone = fx.register(&token('a')).await;
            fx.register(&token('b')).await;
            fx.watch().await;
            let mut ws = fx.connect(&phone).await;

            fx.ask('1', "pending", 15).await;
            tokio::select! {
                () = read(&mut ws) => {}
                () = async {
                    assert_eq!(fx.call().await.token, token('b'));
                    fx.no_call(QUIET).await;
                } => {}
            }

            // A suspended app's connection stays open but answers nothing.
            fx.ask('2', "pending", 15).await;
            assert_eq!(fx.tokens(2).await, [token('a'), token('b')]);
            drop(ws);
            fx.finish().await;
        },
    )
    .await;
}

/// Any turn may wait for an approval, and only a device can decide it. What
/// is sent never tells the action, nor the chat of a channel.
#[tokio::test]
async fn approvals_notify_only_while_they_can_be_decided() {
    isolated("approvals_notify_only_while_they_can_be_decided", async {
        let mut fx = Fixture::short_grace().await;
        let phone = pair(&fx.pool, Kind::Device).await;
        let binding = fx.binding(&phone).await;
        fx.post(
            &phone,
            &json!({"send_token":token('a'), "preview_key":hex::encode(PREVIEW_KEY)}),
        )
        .await
        .assert_json(200, &fx.status(true));
        // Paired, but notifications were never turned on for it.
        pair(&fx.pool, Kind::Device).await;
        let bot: String = sqlx::query_scalar("SELECT name FROM croffle.bots WHERE id = $1")
            .bind(fx.bot)
            .fetch_one(&fx.pool)
            .await
            .expect("bot name");
        let alert = |session: i64, body: &str| {
            json!({
                "kind":"answer_needed", "session_id":session.to_string(), "binding":binding,
                "title":format!("{bot} · Approval needed"), "body":body, "approval":true
            })
        };
        let in_chat = alert(fx.session, "Open the chat to review this request.");

        // Asked for before the engine started: never sent.
        let turn = fx.turn(fx.session, "").await;
        fx.approval(fx.session, Some(turn)).await;
        fx.watch().await;

        // Tried again with the same ID while nobody has decided, and also in
        // a scheduled turn, whose reply alone is called scheduled.
        let scheduled = fx.event("scheduled", "private instructions").await;
        let turn = fx.turn(fx.session, &scheduled.to_string()).await;
        fx.answer_next(StatusCode::BAD_GATEWAY);
        let (_, cursor) = fx.approval(fx.session, Some(turn)).await;
        let first = fx.call().await;
        assert_eq!(first.kind, "answer_needed");
        assert_eq!(first.decrypt(&PREVIEW_KEY), in_chat);
        assert_eq!(live_alert(fx.preview(&phone, cursor).await), in_chat);
        let retry = fx.call().await;
        assert_eq!(retry.id, first.id);
        assert_eq!(retry.decrypt(&PREVIEW_KEY), in_chat);
        fx.no_call(NO_RETRY).await;

        // A decision ends the retries.
        for state in ["approved", "denied"] {
            fx.answer_next(StatusCode::SERVICE_UNAVAILABLE);
            let (id, cursor) = fx.approval(fx.session, Some(turn)).await;
            let failed = fx.call().await;
            assert_ne!(failed.id, first.id);
            fx.decide(id, state).await;
            fx.no_retry(&failed).await;
            fx.preview(&phone, cursor)
                .await
                .assert_json(400, r#"{"error":"invalid"}"#);
        }

        // Work for another bot reports to that bot, but cannot be approved
        // by it. An action a user typed belongs to no turn.
        let brief = fx.event("assignment", "brief").await;
        let turn = fx.turn(fx.session, &brief.to_string()).await;
        for turn in [Some(turn), None] {
            fx.approval(fx.session, turn).await;
            assert_eq!(fx.call().await.decrypt(&PREVIEW_KEY), in_chat);
        }

        // One left behind by a turn that stops or no longer runs.
        for stopped in [
            "UPDATE croffle.sessions SET cancel_requested = true WHERE id = $1",
            "UPDATE croffle.sessions SET lease_expires = now() - interval '1 s' WHERE id = $1",
            "UPDATE croffle.sessions SET ai_turn = NULL WHERE id = $1",
        ] {
            let turn = fx.turn(fx.session, "").await;
            sqlx::query(stopped)
                .bind(fx.session)
                .execute(&fx.pool)
                .await
                .expect("stop the turn");
            let (_, cursor) = fx.approval(fx.session, Some(turn)).await;
            fx.preview(&phone, cursor)
                .await
                .assert_json(400, r#"{"error":"invalid"}"#);
        }
        fx.no_call(QUIET).await;

        // A channel's session stays hidden; its approvals do not, and
        // nothing else in it notifies.
        let channel = fx.channel().await;
        let turn = fx.turn(channel, "").await;
        let (_, cursor) = fx.approval(channel, Some(turn)).await;
        let hidden = alert(0, "Open Croffle to review this request.");
        assert_eq!(fx.call().await.decrypt(&PREVIEW_KEY), hidden);
        assert_eq!(live_alert(fx.preview(&phone, cursor).await), hidden);
        fx.event_in(channel, fx.bot, "assistant", "to the channel")
            .await;
        fx.no_call(QUIET).await;
        fx.finish().await;
    })
    .await;
}

#[tokio::test]
async fn a_device_that_received_a_request_gets_no_notification() {
    isolated(
        "a_device_that_received_a_request_gets_no_notification",
        async {
            let mut fx = Fixture::start().await;
            let phone = fx.register(&token('a')).await;
            fx.register(&token('b')).await;
            fx.watch().await;
            let mut ws = fx.connect(&phone).await;
            let turn = fx.turn(fx.session, "").await;
            let channel = fx.channel().await;
            let hidden = fx.turn(channel, "").await;

            for (session, turn) in [(fx.session, turn), (channel, hidden)] {
                fx.approval(session, Some(turn)).await;
                tokio::select! {
                    () = read(&mut ws) => {}
                    () = async {
                        assert_eq!(fx.call().await.token, token('b'));
                        fx.no_call(QUIET).await;
                    } => {}
                }
            }
            drop(ws);
            fx.finish().await;
        },
    )
    .await;
}

/// A phone learns nothing while someone is at a computer that shows the same
/// alerts, and then only what is still new, once for each chat.
#[tokio::test]
async fn phones_wait_while_a_computer_is_in_use() {
    isolated("phones_wait_while_a_computer_is_in_use", async {
        let mut fx = Fixture::short_grace().await;
        let phone = fx.phone(&token('a')).await;
        fx.register(&token('b')).await;
        fx.watch().await;
        let computer = fx.computer().await;

        // Any other destination is alerted at once, as ever.
        fx.reply().await;
        assert_eq!(fx.call().await.token, token('b'));
        fx.held(1).await;
        fx.event("ai_started", "").await;
        fx.event("assistant", "the newest answer").await;
        assert_eq!(fx.call().await.token, token('b'));
        for _ in 0..2 {
            fx.approval(fx.session, None).await;
            assert_eq!(fx.call().await.token, token('b'));
        }
        fx.held(3).await;
        fx.no_call(QUIET).await;

        fx.idle(&computer).await;
        let mut bodies = Vec::new();
        for _ in 0..3 {
            let call = fx.call().await;
            assert_eq!(call.token, token('a'));
            let body = call.decrypt(&PREVIEW_KEY)["body"]
                .as_str()
                .map(str::to_owned);
            bodies.push(body.expect("a body"));
        }
        bodies.sort();
        let approval = "Open the chat to review this request.";
        assert_eq!(bodies, [approval, approval, "the newest answer"]);
        fx.held(0).await;
        fx.no_call(QUIET).await;

        // Nobody is at the computer any more.
        fx.reply().await;
        assert_eq!(fx.tokens(2).await, [token('a'), token('b')]);

        // The limit is one choice for every device.
        let changed = fx.alerts(&phone, json!({"phone_after":5})).await;
        assert_eq!(changed["phone_after"], 5);
        fx.reply().await;
        assert_eq!(fx.call().await.token, token('b'));
        fx.held(1).await;
        fx.no_call(QUIET).await;
        fx.alerts(&computer, json!({"phone_after":3})).await;
        assert_eq!(fx.call().await.token, token('a'));
        fx.finish().await;
    })
    .await;
}

#[tokio::test]
async fn only_later_input_confirms_an_alert() {
    isolated("only_later_input_confirms_an_alert", async {
        let mut fx = Fixture::start().await;
        fx.phone(&token('a')).await;
        fx.watch().await;
        let computer = fx.computer().await;
        let other = pair(&fx.pool, Kind::Device).await;
        let chat = format!("chat:{}", fx.session);

        // Input before the reply, in another chat, or in another app is no
        // confirmation, nor is a chat that is merely visible.
        fx.input(&computer, 0, Some(&chat), true).await;
        fx.event("ai_started", "").await;
        let reply = fx.event("assistant", "answer").await;
        fx.input(&computer, 60_000, Some(&chat), true).await;
        fx.input(&computer, 0, Some("chat:987"), true).await;
        fx.input(&computer, 0, None, true).await;
        sqlx::query("INSERT INTO croffle.chat_reads (session_id, cursor) VALUES ($1, $2)")
            .bind(fx.session)
            .bind(reply)
            .execute(&fx.pool)
            .await
            .expect("mark the chat read");
        fx.held(1).await;
        fx.idle(&computer).await;
        assert_eq!(fx.call().await.token, token('a'));

        // On any device, both for what is withheld already and for what is
        // still about to be.
        for (device, view) in [(&computer, chat.as_str()), (&other, "inbox")] {
            fx.input(&computer, 0, None, true).await;
            fx.reply().await;
            fx.held(1).await;
            fx.input(device, 0, Some(view), false).await;
            fx.held(0).await;
            fx.ask('1', "pending", 15).await;
            fx.input(device, 0, Some(view), false).await;
            fx.no_call(QUIET).await;
            fx.held(0).await;
            fx.idle(&computer).await;
            fx.no_call(QUIET).await;
            sqlx::query("DELETE FROM croffle.asking")
                .execute(&fx.pool)
                .await
                .expect("forget the question");
        }

        // Without any computer, too.
        fx.reply().await;
        fx.input(&other, 0, Some(&chat), false).await;
        fx.no_call(QUIET).await;
        fx.finish().await;
    })
    .await;
}

#[tokio::test]
async fn what_ended_while_withheld_is_not_sent() {
    isolated("what_ended_while_withheld_is_not_sent", async {
        let mut fx = Fixture::short_grace().await;
        let phone = fx.phone(&token('a')).await;
        fx.watch().await;
        let computer = fx.computer().await;

        fx.event("user", "a question").await;
        fx.event("ai_started", "").await;
        let failed = fx.event("ai_failed", "limited").await;
        fx.held(1).await;
        fx.ask('1', "pending", 15).await;
        fx.ask_with('2', "pending", 15, &card("text", "Which city?"))
            .await;
        fx.ask('3', "pending", 15).await;
        let (approval, _) = fx.approval(fx.session, None).await;
        fx.held(5).await;
        fx.resolve('1').await;
        fx.resolve('3').await;
        fx.decide(approval, "approved").await;
        fx.post_to(
            &computer,
            "/api/inbox",
            &json!({"resolve":format!("failure:{failed}")}),
        )
        .await
        .assert_json(200, r#"{"ok":true}"#);
        fx.idle(&computer).await;
        let left = fx.call().await.decrypt(&PREVIEW_KEY);
        assert_eq!(left["question"]["request_id"], question_id('2'));
        fx.no_call(QUIET).await;
        fx.held(0).await;

        // The phone's own choice counts when it would be sent.
        fx.input(&computer, 0, None, true).await;
        fx.reply().await;
        fx.held(1).await;
        fx.alerts(&phone, json!({"replies":false})).await;
        fx.idle(&computer).await;
        fx.no_call(QUIET).await;
        fx.held(0).await;
        fx.alerts(&phone, json!({"replies":true})).await;

        // A new registration gets nothing old, nor does one that ended.
        for registration in [
            json!({"send_token":token('b'),"push_only":true}),
            json!({"send_token":null}),
        ] {
            fx.input(&computer, 0, None, true).await;
            fx.reply().await;
            fx.held(1).await;
            fx.post(&phone, &registration).await;
            fx.held(0).await;
            fx.idle(&computer).await;
            fx.no_call(QUIET).await;
        }
        fx.finish().await;
    })
    .await;
}

#[tokio::test]
async fn a_computer_withholds_only_what_it_shows_itself() {
    isolated("a_computer_withholds_only_what_it_shows_itself", async {
        let mut fx = Fixture::start().await;
        let phone = fx.phone(&token('a')).await;
        fx.watch().await;
        let computer = fx.computer().await;
        let chat = format!("chat:{}", fx.session);

        fx.alerts(&computer, json!({"replies":false})).await;
        fx.reply().await;
        assert_eq!(fx.call().await.token, token('a'));
        fx.ask('1', "pending", 15).await;
        fx.held(1).await;
        // What is withheld already goes out once the computer is muted.
        fx.alerts(&computer, json!({"chat":chat,"mode":"muted"}))
            .await;
        assert_eq!(fx.call().await.token, token('a'));
        fx.ask('2', "pending", 15).await;
        assert_eq!(fx.call().await.token, token('a'));

        // The view in front there does not alert, but someone is there.
        fx.alerts(&computer, json!({"chat":chat,"mode":"always"}))
            .await;
        fx.alerts(&computer, json!({"tab":"one","view":chat})).await;
        fx.reply().await;
        fx.held(1).await;
        fx.no_call(QUIET).await;
        fx.idle(&computer).await;
        assert_eq!(fx.call().await.token, token('a'));

        // Neither a device that is no computer nor the phone's own input.
        fx.input(&computer, 0, Some("chat:987"), false).await;
        fx.input(&phone, 0, Some("chat:987"), true).await;
        fx.reply().await;
        assert_eq!(fx.call().await.token, token('a'));
        fx.finish().await;
    })
    .await;
}

#[tokio::test]
async fn a_closed_computer_counts_until_a_reload_would_be_back() {
    isolated(
        "a_closed_computer_counts_until_a_reload_would_be_back",
        async {
            let mut fx = Fixture::start().await;
            fx.phone(&token('a')).await;
            fx.watch().await;
            let computer = fx.computer().await;
            let first = fx.connect(&computer).await;
            let second = fx.connect(&computer).await;
            fx.reply().await;
            fx.held(1).await;

            drop(first);
            fx.no_call(QUIET).await;
            assert!(!fx.disconnected(&computer).await, "one is still open");
            drop(second);
            fx.wait_disconnected(&computer, true).await;
            fx.no_call(QUIET).await;
            let again = fx.connect(&computer).await;
            fx.wait_disconnected(&computer, false).await;
            drop(again);
            fx.wait_disconnected(&computer, true).await;
            // Input that is reported afterwards shows that it is in use.
            fx.input(&computer, 0, None, true).await;
            assert!(!fx.disconnected(&computer).await);

            drop(fx.connect(&computer).await);
            fx.wait_disconnected(&computer, true).await;
            sqlx::query(
                "UPDATE croffle.computer_inputs \
                 SET disconnected_at = now() - interval '16 seconds' WHERE device_id = $1",
            )
            .bind(computer.id)
            .execute(&fx.pool)
            .await
            .expect("simulated settling");
            assert_eq!(fx.call().await.token, token('a'));
            fx.finish().await;
        },
    )
    .await;
}

#[tokio::test]
async fn withheld_alerts_survive_a_restart() {
    isolated("withheld_alerts_survive_a_restart", async {
        let mut fx = Fixture::start().await;
        fx.phone(&token('a')).await;
        // Its workers end with the runtime, as they do with a process.
        let earlier = tokio::runtime::Runtime::new().expect("another runtime");
        let (options, origin) = (fx.db.options(), fx.origin.clone());
        earlier
            .spawn(async move {
                let pool = db::connect(options).await.expect("another pool");
                let state = with_gateway(&pool, &origin, TIMING);
                let started = state.notifications.start(&state).await;
                started.expect("start notifications");
            })
            .await
            .expect("the earlier engine");
        let computer = fx.computer().await;
        fx.reply().await;
        fx.event("user", "a question").await;
        fx.event("ai_started", "").await;
        fx.event("ai_failed", "limited").await;
        fx.held(2).await;
        earlier.shutdown_background();

        fx.watch().await;
        fx.no_call(QUIET).await;
        fx.held(2).await;
        fx.idle(&computer).await;
        assert_eq!(fx.tokens(2).await, [token('a'), token('a')]);
        fx.no_call(QUIET).await;
        fx.finish().await;
    })
    .await;
}

#[tokio::test]
async fn many_withheld_alerts_are_all_sent_and_block_nobody() {
    const MANY: usize = 150;
    isolated(
        "many_withheld_alerts_are_all_sent_and_block_nobody",
        async {
            let mut fx = Fixture::start().await;
            fx.phone(&token('a')).await;
            fx.watch().await;
            let computer = fx.computer().await;
            // More at once than can wait their grace period. The log takes one
            // at a time, and what waits for one of the ten connections longer
            // than five seconds fails, so a few are stored side by side.
            futures_util::StreamExt::for_each_concurrent(
                futures_util::stream::iter(0..MANY),
                5,
                async |_| {
                    fx.approval(fx.session, None).await;
                },
            )
            .await;
            fx.register(&token('b')).await;
            fx.reply().await;
            assert_eq!(fx.call().await.token, token('b'));
            fx.held(MANY + 1).await;

            fx.idle(&computer).await;
            let mut ids = std::collections::HashSet::new();
            for _ in 0..=MANY {
                let call = fx.call().await;
                assert_eq!(call.token, token('a'));
                assert!(ids.insert(call.id), "sent twice");
            }
            fx.no_call(QUIET).await;
            fx.finish().await;
        },
    )
    .await;
}

#[tokio::test]
async fn web_push_to_a_phone_waits_too() {
    isolated("web_push_to_a_phone_waits_too", async {
        let mut fx = Fixture::start().await;
        let phone = pair(&fx.pool, Kind::Device).await;
        fx.alerts(&phone, json!({"replies":true})).await;
        let proxy_key = "ab".repeat(32);
        let ingress = IngressPolicy::from_lookup(|name| {
            (name == PROXY_KEY).then(|| proxy_key.clone().into())
        })
        .expect("proxy");
        let server = TestServer::serve(http::router(fx.state.clone()), ingress).await;
        let (auth, proof) = (
            bearer(&phone.key),
            format!("X-Croffle-Proxy-Key: {proxy_key}"),
        );
        let headers = [
            JSON,
            &auth,
            &proof,
            "X-Forwarded-For: 127.0.0.1",
            "X-Forwarded-Proto: https",
        ];
        let status = support::request(server.addr(), "GET", WEB_ROUTE, &headers).await;
        let status: Value = serde_json::from_str(&status.body).expect("web status");
        let subscription = json!({
            "endpoint":WEB_ENDPOINT, "keys":{"p256dh":status["public_key"],"auth":WEB_AUTH}
        });
        let post = async |body: Value| {
            let body = body.to_string();
            support::request_with_body(server.addr(), "POST", WEB_ROUTE, &headers, &body).await
        };
        for bad in [
            json!({"subscription":null,"push_only":true}),
            json!({"subscription":subscription,"push_only":null}),
        ] {
            post(bad).await.assert_json(400, r#"{"error":"invalid"}"#);
        }
        let push_only = async || -> bool {
            sqlx::query_scalar("SELECT push_only FROM croffle.notifications WHERE web_push")
                .fetch_one(&fx.pool)
                .await
                .expect("the subscription")
        };
        for (body, expected) in [
            (json!({"subscription":subscription}), false),
            (json!({"subscription":subscription,"push_only":true}), true),
        ] {
            assert_eq!(post(body).await.status, 200);
            assert_eq!(push_only().await, expected);
        }

        // Never released here: a test must not reach a real push service.
        fx.watch().await;
        let computer = fx.computer().await;
        fx.reply().await;
        fx.held(1).await;
        let chat = format!("chat:{}", fx.session);
        fx.input(&computer, 0, Some(&chat), true).await;
        fx.held(0).await;
        fx.no_call(QUIET).await;
        server.stop().await;
        fx.finish().await;
    })
    .await;
}

#[tokio::test]
async fn a_test_push_goes_to_the_calling_device_alone_whatever_holds_real_alerts() {
    isolated(
        "a_test_push_goes_to_the_calling_device_alone_whatever_holds_real_alerts",
        async {
            let mut fx = Fixture::start().await;
            let phone = fx.phone(&token('a')).await;
            let other = fx.phone(&token('b')).await;
            let off = pair(&fx.pool, Kind::Device).await;
            fx.alerts(&phone, json!({"important":false})).await;
            // The app is open, so its view counts.
            let _open = fx.connect(&phone).await;
            fx.post_to(&phone, ALERTS, &json!({"tab":"a","view":"inbox"}))
                .await
                .assert_json(200, r#"{"ok":true}"#);
            fx.post_to(&phone, ALERTS, &json!({"language":"ko"}))
                .await
                .assert_json(200, r#"{"ok":true}"#);
            // The other phone's reply waits for a computer that is in use.
            fx.computer().await;
            fx.watch().await;
            fx.reply().await;
            fx.held(1).await;

            fx.trial(&off)
                .await
                .assert_json(200, r#"{"result":"not_enabled"}"#);
            fx.trial(&phone)
                .await
                .assert_json(200, r#"{"result":"sent","generic":false}"#);
            let call = fx.call().await;
            assert_eq!(call.token, token('a'));
            assert_eq!(call.kind, "answer_needed");
            assert_eq!(
                call.decrypt(&PREVIEW_KEY),
                json!({
                    "kind": "answer_needed",
                    "session_id": "inbox",
                    "binding": fx.binding(&phone).await,
                    "title": "Croffle",
                    "body": "테스트 알림이에요. 이 기기에서 알림을 받을 수 있어요.",
                })
            );

            let again = fx.trial(&phone).await;
            assert_eq!(again.status, 200);
            let again: Value = serde_json::from_str(&again.body).expect("outcome");
            assert_eq!(again["result"], "too_soon");
            let wait = again["retry_after"].as_u64().expect("whole seconds");
            assert!((1..=60).contains(&wait), "{wait}");
            fx.no_call(NO_RETRY).await;
            fx.held(1).await;

            // The interval is each device's own.
            fx.trial(&other)
                .await
                .assert_json(200, r#"{"result":"sent","generic":false}"#);
            assert_eq!(fx.call().await.token, token('b'));
            fx.held(1).await;
            fx.finish().await;
        },
    )
    .await;
}

#[tokio::test]
async fn a_test_push_tells_why_it_was_not_sent_and_is_not_repeated() {
    isolated(
        "a_test_push_tells_why_it_was_not_sent_and_is_not_repeated",
        async {
            let mut fx = Fixture::start().await;
            for (status, outcome, enabled) in [
                (
                    StatusCode::NO_CONTENT,
                    r#"{"result":"sent","generic":true}"#,
                    true,
                ),
                (StatusCode::FORBIDDEN, r#"{"result":"refused"}"#, true),
                (StatusCode::BAD_GATEWAY, r#"{"result":"unavailable"}"#, true),
                (
                    StatusCode::TOO_MANY_REQUESTS,
                    r#"{"result":"unavailable"}"#,
                    true,
                ),
                (StatusCode::GONE, r#"{"result":"gone"}"#, false),
                (StatusCode::UNAUTHORIZED, r#"{"result":"gone"}"#, false),
            ] {
                let device = fx.register(&token('c')).await;
                fx.answer_next(status);
                fx.trial(&device).await.assert_json(200, outcome);
                let call = fx.call().await;
                assert_eq!((call.token, call.sealed), (token('c'), None));
                // A phone that left the app before the answer asks here.
                let mut known = live_alert(fx.get(&device).await);
                let tested = known["tested"].take();
                assert_eq!(
                    tested,
                    serde_json::from_str::<Value>(outcome).expect("outcome")
                );
                assert_eq!(known["enabled"], enabled);
            }
            fx.no_call(NO_RETRY).await;
            fx.finish().await;
        },
    )
    .await;
}

#[tokio::test]
async fn a_test_push_outlives_the_connection_of_a_phone_but_not_its_registration() {
    isolated(
        "a_test_push_outlives_the_connection_of_a_phone_but_not_its_registration",
        async {
            let mut fx = Fixture::start().await;
            let phone = fx.phone(&token('a')).await;
            // Whichever request comes second is refused at once, and the
            // connection of the one that waits is dropped.
            tokio::select! {
                _ = fx.trial(&phone) => {}
                _ = fx.trial(&phone) => {}
            }
            assert_eq!(fx.call().await.token, token('a'));
            // The phone still learns how it went once it is back.
            let deadline = tokio::time::Instant::now() + CALL_WAIT;
            loop {
                let known = live_alert(fx.get(&phone).await);
                if known["tested"] == json!({"result":"sent","generic":false}) {
                    break;
                }
                assert_eq!(known["tested"], Value::Null, "on its way");
                assert!(tokio::time::Instant::now() < deadline, "no result");
                tokio::time::sleep(TIMING.poll).await;
            }

            let phone = fx.phone(&token('b')).await;
            tokio::select! {
                _ = fx.trial(&phone) => {}
                _ = fx.trial(&phone) => {}
            }
            Auth::new(fx.pool.clone())
                .revoke(phone.id)
                .await
                .expect("revoke");
            fx.no_call(NO_RETRY).await;
            fx.finish().await;
        },
    )
    .await;
}

/// Runs `test`, whose body is `body`, in a child process with an AI home of
/// its own. The child logs everything down to `DEBUG`, which must not hold
/// a send token.
async fn isolated(test: &str, body: impl Future<Output = ()>) {
    if std::env::var_os(CHILD).is_some() {
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::DEBUG)
            .init();
        return body.await;
    }
    let place = tempfile::tempdir().expect("temporary directory");
    std::fs::set_permissions(place.path(), std::fs::Permissions::from_mode(0o700))
        .expect("private directory");
    let (_, module) = module_path!().split_once("::").expect("crate prefix");
    let test = format!("{module}::{test}");
    let mut command = tokio::process::Command::new(std::env::current_exe().expect("test binary"));
    command
        .args([test.as_str(), "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, "1")
        .env(ai::HOME, place.path().join("ai"))
        .env_remove(secrets::KEY_VAR)
        .env_remove(GATEWAY_URL)
        .env_remove(WEB_PUSH_SUBJECT)
        .kill_on_drop(true);
    let output = tokio::time::timeout(CHILD_WAIT, command.output())
        .await
        .expect("child test ends in time")
        .expect("run child test");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && stdout.contains("test result: ok. 1 passed"),
        "child test failed:\n{stdout}\n{stderr}"
    );
    for secret in [WEB_ENDPOINT, WEB_AUTH, "https://private.example.com"] {
        assert!(
            !stdout.contains(secret) && !stderr.contains(secret),
            "a subscription or secure form site was logged"
        );
    }
    for secret in [hex::encode(PREVIEW_KEY), PRIVATE_REPLY.to_owned()] {
        assert!(
            !stdout.contains(&secret) && !stderr.contains(&secret),
            "preview material was logged"
        );
    }
    for digit in ['a', 'b', 'c'] {
        let token = token(digit);
        assert!(!stdout.contains(&token), "a token was logged");
        assert!(!stderr.contains(&token), "a token was logged");
    }
}
