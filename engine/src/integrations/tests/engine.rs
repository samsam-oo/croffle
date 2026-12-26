//! The engine under test: a database of its own, the real HTTP application
//! on loopback, two paired devices, and a mock [`Composio`].

use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;
use std::str::FromStr;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::Router;
use croffle_proto::v1;
use reqwest::Method;
use reqwest::header::{AUTHORIZATION, HOST, ORIGIN};
use serde_json::{Value, json};
use sqlx::postgres::PgConnectOptions;
use sqlx::{AssertSqlSafe, Connection, PgConnection, PgPool};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

use super::composio::{Composio, Membership};
use crate::ai::tools::{self, Context, Focus};
use crate::auth::{Auth, Credentials, Kind};
use crate::config::ApprovalMode;
use crate::http::{AppState, router};
use crate::ingress::IngressPolicy;
use crate::{Fault, db, outbound, secrets, server};

/// Longest wait for a state change or a tool call.
const WAIT: Duration = Duration::from_secs(20);
const POLL: Duration = Duration::from_millis(20);
const INTEGRATIONS: &str = "/api/integrations";
const CHOICES: &str = "/api/integrations/choices";
const PREVIEW: &str = "/api/notifications/preview";
/// `Host` of the engine reached over plain HTTP on another host than
/// loopback.
const LAN: &str = "croffle.example:8080";
/// Origin of the app there.
pub(super) const LAN_ORIGIN: &str = "http://croffle.example:8080";

/// A migrated database of its own in the cluster of `DATABASE_URL`.
pub(super) struct Database {
    cluster: PgConnectOptions,
    name: String,
    pub(super) pool: PgPool,
}

impl Database {
    pub(super) async fn create() -> Self {
        let url = std::env::var("DATABASE_URL").expect(
            "DATABASE_URL must point at an isolated, disposable PostgreSQL cluster whose role \
             can create databases",
        );
        let cluster = PgConnectOptions::from_str(&url).expect("DATABASE_URL parses");
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        let name = format!("croffle_test_apps_{}_{nanos}", std::process::id());
        administer(&cluster, format!(r#"CREATE DATABASE "{name}""#)).await;
        let pool = db::connect(cluster.clone().database(&name))
            .await
            .expect("connect to the test database");
        db::migrate(&pool).await.expect("migrate the test database");
        Self {
            cluster,
            name,
            pool,
        }
    }

    pub(super) async fn remove(self) {
        self.pool.close().await;
        let drop = format!(r#"DROP DATABASE IF EXISTS "{}" WITH (FORCE)"#, self.name);
        administer(&self.cluster, drop).await;
    }
}

async fn administer(cluster: &PgConnectOptions, statement: String) {
    let mut admin = PgConnection::connect_with(cluster)
        .await
        .expect("connect to the test cluster");
    sqlx::raw_sql(AssertSqlSafe(statement))
        .execute(&mut admin)
        .await
        .expect("administer the test cluster");
    admin.close().await.expect("close the admin connection");
}

pub(super) async fn pair(pool: &PgPool) -> Credentials {
    let auth = Auth::new(pool.clone());
    let token = auth.issue(Kind::Device).await.expect("issue a token");
    auth.redeem(&token, Kind::Device, IpAddr::V4(Ipv4Addr::LOCALHOST))
        .await
        .expect("pair a device")
}

/// Serves `app` on a loopback port until the test ends; answers its base
/// URL.
async fn serve(app: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    let policy = IngressPolicy::default();
    tokio::spawn(server::serve(listener, app, policy, std::future::pending()));
    base
}

/// A bot's running turn.
#[derive(Clone, Copy)]
pub(super) struct Turn {
    pub(super) bot: i64,
    session: i64,
    pub(super) cursor: i64,
    /// Decides the bot's calls, which has no stored approval policy.
    mode: ApprovalMode,
}

impl Turn {
    pub(super) fn manual(self) -> Self {
        Self {
            mode: ApprovalMode::Manual,
            ..self
        }
    }
}

/// A sign-in started in Settings.
pub(super) struct SignIn {
    pub(super) attempt: String,
    /// The connection it is for at the provider.
    pub(super) connection: String,
    pub(super) url: String,
}

pub(super) struct Engine {
    pub(super) composio: Composio,
    pub(super) state: AppState,
    pub(super) device: Credentials,
    pub(super) other: Credentials,
    database: Database,
    base: String,
    composio_base: String,
    http: reqwest::Client,
    /// Every API answer so far.
    answers: Mutex<Vec<String>>,
}

impl Engine {
    /// Starts like the real engine, which sets up its keys before it serves:
    /// only for the child process of [`isolated`](super::isolated).
    pub(super) async fn start() -> Self {
        let database = Database::create().await;
        secrets::initialize(&database.pool)
            .await
            .expect("set up the engine's keys");
        Self::serving(database).await
    }

    /// Serves `database` with whatever keys this process has set up.
    pub(super) async fn serving(database: Database) -> Self {
        let device = pair(&database.pool).await;
        let other = pair(&database.pool).await;
        let state = AppState::new(database.pool.clone());
        let composio = Composio::default();
        Self {
            base: serve(router(state.clone())).await,
            composio_base: serve(composio.router()).await,
            composio,
            state,
            device,
            other,
            database,
            http: outbound::client().expect("HTTP client"),
            answers: Mutex::default(),
        }
    }

    pub(super) async fn finish(self) {
        self.database.remove().await;
    }

    pub(super) fn pool(&self) -> &PgPool {
        &self.database.pool
    }

    /// Makes `key` open `project` at the mock.
    pub(super) fn accept(&self, key: &str, project: &str) {
        self.composio.accept(key, project, &self.composio_base);
    }

    /// Makes `key` a person's with `memberships` at the mock.
    pub(super) fn admit(&self, key: &str, memberships: &[Membership]) {
        self.composio.admit(key, memberships, &self.composio_base);
    }

    /// Waits until every session that could run a tool is deleted, which
    /// the engine does in the background.
    pub(super) async fn closed(&self) {
        tokio::time::timeout(WAIT, async {
            while self.composio.running() > 0 {
                tokio::time::sleep(POLL).await;
            }
        })
        .await
        .expect("sessions are deleted in time");
    }

    // The HTTP API, as the app uses it.

    /// `GET path`, or `POST` with `body`, with device key `key` under the
    /// `Host` name `host`; answers the status and JSON body.
    pub(super) async fn request(
        &self,
        key: &str,
        host: &str,
        path: &str,
        body: Option<&Value>,
    ) -> (u16, Value) {
        self.send(key, host, None, path, body).await
    }

    /// Reads the integrations, or posts the change `op`, at the engine's
    /// [`LAN`] host as a page of `origin` does; answers the status and JSON
    /// body.
    pub(super) async fn page(&self, key: &str, origin: &str, op: Option<&Value>) -> (u16, Value) {
        self.send(key, LAN, Some(origin), INTEGRATIONS, op).await
    }

    async fn send(
        &self,
        key: &str,
        host: &str,
        origin: Option<&str>,
        path: &str,
        body: Option<&Value>,
    ) -> (u16, Value) {
        let method = if body.is_some() {
            Method::POST
        } else {
            Method::GET
        };
        let mut request = self
            .http
            .request(method, format!("{}{path}", self.base))
            .header(HOST, host)
            .header(AUTHORIZATION, format!("Bearer {key}"));
        if let Some(origin) = origin {
            request = request.header(ORIGIN, origin);
        }
        if let Some(body) = body {
            request = request.json(body);
        }
        let response = request.send().await.expect("an answer");
        let status = response.status().as_u16();
        let text = response.text().await.expect("a body");
        let answer = serde_json::from_str(&text).expect("a JSON body");
        self.answers.lock().expect("answers").push(text);
        (status, answer)
    }

    async fn as_device(&self, path: &str, body: Option<&Value>) -> (u16, Value) {
        self.request(&self.device.key, "localhost", path, body)
            .await
    }

    pub(super) async fn overview(&self) -> Value {
        let (status, overview) = self.as_device(INTEGRATIONS, None).await;
        assert_eq!(status, 200, "{overview}");
        overview
    }

    /// Account `id` as Settings shows it, `null` when it is gone.
    pub(super) async fn account(&self, id: &str) -> Value {
        let overview = self.overview().await;
        let accounts = overview["accounts"].as_array().expect("accounts");
        let account = accounts.iter().find(|account| account["id"] == id);
        account.cloned().unwrap_or(Value::Null)
    }

    /// Applies the change `op`; answers its answer.
    pub(super) async fn change(&self, op: Value) -> Value {
        let (status, answer) = self.as_device(INTEGRATIONS, Some(&op)).await;
        assert_eq!(status, 200, "{} {answer}", op["op"]);
        answer
    }

    /// The status of the refused change `op`.
    pub(super) async fn refused(&self, op: Value) -> u16 {
        let (status, answer) = self.as_device(INTEGRATIONS, Some(&op)).await;
        assert!(answer["error"].is_string(), "{} {answer}", op["op"]);
        status
    }

    pub(super) async fn add_profile(&self, name: &str, key: &str) -> String {
        let op = json!({"op": "add_profile", "provider": "composio", "name": name, "api_key": key});
        id(&self.change(op).await)
    }

    /// Adds the profile `name` with a person's `key` for `organization`.
    pub(super) async fn add_personal(&self, name: &str, key: &str, organization: &str) -> String {
        id(&self.change(personal(name, key, Some(organization))).await)
    }

    pub(super) async fn assign(&self, account: &str, bots: Value) {
        self.change(json!({"op": "assign", "id": account, "bot_ids": bots}))
            .await;
    }

    pub(super) async fn start_sign_in(
        &self,
        profile: &str,
        app: &str,
        reconnect: Option<&str>,
    ) -> SignIn {
        let mut op = json!({"op": "start", "profile_id": profile, "app": app});
        if let Some(account) = reconnect {
            op["reconnect_id"] = account.into();
        }
        let started = self.change(op).await;
        let url = started["url"].as_str().expect("a link").to_owned();
        SignIn {
            attempt: started["attempt"].as_str().expect("an ID").to_owned(),
            connection: Composio::behind(&url),
            url,
        }
    }

    pub(super) async fn poll(&self, attempt: &str) -> Value {
        self.change(json!({"op": "poll", "attempt": attempt})).await
    }

    /// Starts a sign-in to Gmail that the user completes as `identity`.
    pub(super) async fn signed_in(
        &self,
        profile: &str,
        reconnect: Option<&str>,
        identity: Option<&str>,
    ) -> SignIn {
        let sign_in = self.start_sign_in(profile, "gmail", reconnect).await;
        self.composio.sign_in(&sign_in.connection, identity);
        let polled = self.poll(&sign_in.attempt).await;
        assert_eq!(polled["status"], "ready", "{polled}");
        assert_eq!(polled["identity"], json!(identity));
        sign_in
    }

    /// Connects the Gmail account `identity` as `label` for `bots`.
    pub(super) async fn connect(
        &self,
        profile: &str,
        identity: &str,
        label: &str,
        bots: Value,
    ) -> Gmail {
        let sign_in = self.signed_in(profile, None, Some(identity)).await;
        let finish = finish(&sign_in.attempt, label, bots);
        Gmail {
            id: id(&self.change(finish).await),
            connection: sign_in.connection,
        }
    }

    /// Every connection of `profile`'s project, read page by page.
    pub(super) async fn existing(&self, profile: &str) -> Vec<Value> {
        let mut accounts = Vec::new();
        let mut cursor = Value::Null;
        loop {
            let op = json!({"op": "existing", "profile_id": profile, "cursor": cursor});
            let page = self.change(op).await;
            let found = page["accounts"].as_array().expect("accounts");
            accounts.extend(found.iter().cloned());
            cursor = page["next_cursor"].clone();
            if cursor.is_null() {
                return accounts;
            }
        }
    }

    /// Adds a reused connection by the change `op` of [`import`].
    pub(super) async fn reuse(&self, op: Value) -> Gmail {
        let connection = id(&op);
        Gmail {
            id: id(&self.change(op).await),
            connection,
        }
    }

    // Chats and the agent's calls.

    /// A new bot whose turn answers a message of the device.
    pub(super) async fn bot(&self, name: &str) -> Turn {
        let device = self.device.id;
        let chat = &self.state.chat;
        let session = chat.create(device, name).await.expect("add a bot");
        let bot = chat.session_bot(device, session).await.expect("its ID");
        let turn = Turn {
            bot,
            session,
            cursor: 0,
            mode: ApprovalMode::Auto,
        };
        self.next_turn(turn).await
    }

    /// Ends `turn` and starts the bot's next one for another message.
    pub(super) async fn next_turn(&self, turn: Turn) -> Turn {
        self.begin(turn, "").await
    }

    /// Like [`Engine::next_turn`], started by a schedule.
    pub(super) async fn scheduled_turn(&self, turn: Turn) -> Turn {
        let scheduled = self.event(turn, "scheduled", "Summarize my inbox").await;
        self.begin(turn, &scheduled.to_string()).await
    }

    async fn begin(&self, turn: Turn, cause: &str) -> Turn {
        let cursor = self.event(turn, "ai_started", cause).await;
        sqlx::query(
            "UPDATE croffle.sessions SET ai_turn = $2, cancel_requested = false, \
             lease = nextval('croffle.session_leases'), \
             lease_expires = now() + interval '1 hour' WHERE id = $1",
        )
        .bind(turn.session)
        .bind(cursor)
        .execute(self.pool())
        .await
        .expect("start the turn");
        Turn { cursor, ..turn }
    }

    async fn event(&self, turn: Turn, kind: &str, text: &str) -> i64 {
        let event = v1::Event {
            kind: kind.to_owned(),
            bot_id: turn.bot,
            session_id: turn.session,
            text: text.to_owned(),
            ..v1::Event::default()
        };
        let events = &self.state.events;
        let stored = events.append(self.device.id, event).await;
        stored.expect("append an event").cursor
    }

    /// Stops `turn` as the user does.
    pub(super) async fn cancel(&self, turn: Turn) {
        let chat = &self.state.chat;
        let cancelled = chat.cancel(self.other.id, turn.session, turn.cursor).await;
        assert_eq!(cancelled, Ok(()));
    }

    /// Starts the agent's `/mcp` request in `turn`.
    pub(super) fn spawn(&self, turn: Turn, request: &Value) -> Call {
        let state = self.state.clone();
        let device = self.device.id;
        let action = format!("/mcp {request}");
        Call(tokio::spawn(async move {
            let context = Context {
                pool: &state.pool,
                events: &state.events,
                nodes: &state.nodes,
                channels: &state.channels,
                device,
                session: turn.session,
                bot: turn.bot,
                turn: turn.cursor,
                approval_mode: turn.mode,
                calls: None,
            };
            let output = tools::execute(&context, &Focus::default(), &action).await?;
            Ok(serde_json::from_str(&output.text).expect("a JSON answer"))
        }))
    }

    pub(super) async fn ask(&self, turn: Turn, request: &Value) -> Result<Value, Fault> {
        self.spawn(turn, request).ended().await
    }

    /// `/mcp list` as (name, choice) of each target.
    pub(super) async fn listed(&self, turn: Turn) -> Vec<(String, Option<String>)> {
        let answer = self.ask(turn, &json!({"op": "list"})).await;
        let answer = answer.expect("a list");
        let text = |value: &Value| value.as_str().map(str::to_owned);
        let servers = answer["servers"].as_array().expect("servers");
        servers
            .iter()
            .map(|server| {
                let name = text(&server["name"]).expect("a name");
                (name, text(&server["choice"]))
            })
            .collect()
    }

    /// The texts of the `ai_tool` events in the chat of `turn`.
    pub(super) async fn steps(&self, turn: Turn) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT text FROM croffle.events \
             WHERE session_id = $1 AND kind = 'ai_tool' ORDER BY cursor",
        )
        .bind(turn.session)
        .fetch_all(self.pool())
        .await
        .expect("read the steps")
    }

    // The questions the user answers.

    /// The open questions of `turn`.
    pub(super) async fn choices(&self, turn: Turn) -> Vec<Value> {
        let (status, answer) = self.as_device(CHOICES, None).await;
        assert_eq!(status, 200, "{answer}");
        let choices = answer["choices"].as_array().expect("choices");
        choices
            .iter()
            .filter(|choice| choice["turn"] == turn.cursor)
            .cloned()
            .collect()
    }

    /// The question of `turn`, once it is another one than `last`.
    pub(super) async fn choice(&self, turn: Turn, last: &str) -> Value {
        tokio::time::timeout(WAIT, async {
            loop {
                if let Some(choice) = self.choices(turn).await.pop()
                    && choice["id"] != last
                {
                    return choice;
                }
                tokio::time::sleep(POLL).await;
            }
        })
        .await
        .expect("the user is asked in time")
    }

    /// The notification of the question `id` as the other device gets it.
    pub(super) async fn notice(&self, id: &Value) -> (u16, Value) {
        let asked: i64 =
            sqlx::query_scalar("SELECT asked FROM croffle.integration_choices WHERE id = $1")
                .bind(id.as_str())
                .fetch_one(self.pool())
                .await
                .expect("the event of the question");
        let body = json!({"cursor": asked.to_string()});
        self.request(&self.other.key, "localhost", PREVIEW, Some(&body))
            .await
    }

    /// Answers `choice` with `accounts` from the other device; answers the
    /// status.
    pub(super) async fn choose(&self, choice: &Value, accounts: &[&str]) -> u16 {
        let body = json!({"id": choice["id"], "selected": accounts});
        let key = &self.other.key;
        self.request(key, "localhost", CHOICES, Some(&body)).await.0
    }

    /// The approval `turn` waits for with an ID above `after`: its ID and
    /// text.
    pub(super) async fn approval(&self, turn: Turn, after: i64) -> (i64, String) {
        tokio::time::timeout(WAIT, async {
            loop {
                let pending: Option<(i64, String)> = sqlx::query_as(
                    "SELECT id, action FROM croffle.approvals \
                     WHERE ai_turn = $1 AND id > $2 AND state = 'pending'",
                )
                .bind(turn.cursor)
                .bind(after)
                .fetch_optional(self.pool())
                .await
                .expect("read approvals");
                if let Some(pending) = pending {
                    return pending;
                }
                tokio::time::sleep(POLL).await;
            }
        })
        .await
        .expect("an approval is asked for in time")
    }

    pub(super) async fn approvals(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM croffle.approvals")
            .fetch_one(self.pool())
            .await
            .expect("count approvals")
    }

    pub(super) async fn decide(&self, approval: i64, approve: bool) {
        let decided = self.state.chat.decide(self.other.id, approval, approve);
        assert_eq!(decided.await, Ok(None));
    }

    // Where a secret must not be.

    /// Asserts that no API answer so far contains one of `secrets`.
    pub(super) fn assert_unanswered(&self, secrets: &[&str]) {
        for answer in self.answers.lock().expect("answers").iter() {
            let found = secrets.iter().any(|secret| answer.contains(secret));
            assert!(!found, "{answer}");
        }
    }

    /// Asserts that `keys` and the generated secret key are in no API answer,
    /// and neither they nor `others`, such as sign-in links, in a table, the
    /// event log included, or a file below the AI home `home`.
    pub(super) async fn assert_secret_free(&self, home: &Path, keys: &[&str], others: &[&str]) {
        let generated = super::generated_key(home);
        let keys: Vec<&str> = keys.iter().copied().chain(generated.as_deref()).collect();
        let secrets: Vec<&str> = keys.iter().chain(others).copied().collect();
        self.assert_unanswered(&keys);
        let tables: Vec<String> = sqlx::query_scalar(
            "SELECT table_name::text FROM information_schema.tables \
             WHERE table_schema = 'croffle' AND table_type = 'BASE TABLE'",
        )
        .fetch_all(self.pool())
        .await
        .expect("list tables");
        assert!(tables.iter().any(|table| table == "events"));
        for table in tables {
            let rows = format!(r#"SELECT t::text FROM croffle."{table}" t"#);
            let rows: Vec<String> = sqlx::query_scalar(AssertSqlSafe(rows))
                .fetch_all(self.pool())
                .await
                .expect("read a table");
            for row in rows {
                let found = secrets.iter().any(|secret| row.contains(secret));
                assert!(!found, "{table}: {row}");
            }
        }
        for (path, content) in files(home) {
            let content = String::from_utf8_lossy(&content);
            let found = secrets.iter().any(|secret| content.contains(secret));
            assert!(!found, "{path}");
        }
    }
}

/// A connected account, of Gmail unless said otherwise, and its connection
/// at the provider.
pub(super) struct Gmail {
    pub(super) id: String,
    pub(super) connection: String,
}

/// A running tool call.
pub(super) struct Call(JoinHandle<Result<Value, Fault>>);

impl Call {
    pub(super) async fn ended(self) -> Result<Value, Fault> {
        tokio::time::timeout(WAIT, self.0)
            .await
            .expect("the call ends in time")
            .expect("the call does not panic")
    }
}

/// The `id` of an answer.
pub(super) fn id(answer: &Value) -> String {
    answer["id"].as_str().expect("an ID").to_owned()
}

/// The change that adds the profile `name` with a person's `key`, for the
/// organization the user picked, if any.
pub(super) fn personal(name: &str, key: &str, organization: Option<&str>) -> Value {
    let mut op = json!({"op": "add_profile", "provider": "composio", "name": name, "api_key": key});
    if let Some(organization) = organization {
        op["org_id"] = organization.into();
    }
    op
}

pub(super) fn finish(attempt: &str, label: &str, bots: Value) -> Value {
    json!({"op": "finish", "attempt": attempt, "label": label, "bot_ids": bots})
}

/// The change that reuses the connection `offered` by [`Engine::existing`].
pub(super) fn import(profile: &str, offered: &Value, label: &str, bots: Value) -> Value {
    json!({
        "op": "import",
        "profile_id": profile,
        "id": offered["id"],
        "app": offered["app"],
        "identity": offered["identity"],
        "label": label,
        "bot_ids": bots,
    })
}

/// Path and content of every file below `dir`.
pub(super) fn files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).expect("read a directory") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            found.extend(files(&path));
        } else {
            let content = std::fs::read(&path).expect("read a file");
            found.push((path.display().to_string(), content));
        }
    }
    found
}
