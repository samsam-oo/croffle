//! Shared helpers: per-test databases, a real TCP server, typed app RPC,
//! and a raw HTTP/1.1 client for bootstrap, external protocols and ingress.
//!
//! The tests run over real TCP and a real PostgreSQL cluster. Database-backed
//! tests need `DATABASE_URL` pointing at an isolated, disposable cluster whose
//! role may create databases. Each test creates and drops its own database,
//! usually a copy of a migrated template that stays in the cluster. A missing
//! `DATABASE_URL` fails those tests; they are never skipped. The ingress tests
//! serve a probe router and the web UI tests a router whose database is never
//! reached; neither needs one.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::io::ErrorKind;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::Router;
use croffle_engine::db::PgPool;
use croffle_engine::ingress::{ALLOW_PUBLIC, IngressPolicy, PROXY_KEY};
use croffle_engine::nodes::Hub;
use croffle_engine::{db, http, server};
use serde_json::{Value, json};
use sqlx::postgres::PgConnectOptions;
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UnixListener, UnixStream};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

pub mod accounts;
pub mod approvals;
pub mod domain;
pub mod engine;
pub mod invitations;
pub mod log;
pub mod mcp;
pub mod node;
pub mod rooms;
#[path = "../../crates/core/src/test_database.rs"]
mod test_database;

/// How far [`pass`] moves the clock at once in a view of a browser. The engine
/// drops a viewer that said nothing for 20 s, so each has to hear from it, and
/// answer, in between.
pub const STEP: Duration = Duration::from_secs(7);
/// Time left for what a test really waits for.
pub const MARGIN: Duration = Duration::from_secs(2);

const RESPONSE_TIMEOUT: Duration = Duration::from_secs(15);
/// Long enough for a browser call that must not come.
const QUIET: Duration = Duration::from_millis(300);
/// Largest request the engine may send to the browser service, in bytes.
const MAX_BROWSER_REQUEST: usize = 131_072;

/// Placeholder credential used where a test needs a password that must
/// never show up in output.
pub const FAKE_PASSWORD: &str = "pl4ceholder-not-a-secret";

/// Obviously fake proxy key of [`Harness::behind_proxy`]; never a real
/// credential.
const FAKE_PROXY_KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn admin_url() -> String {
    std::env::var("DATABASE_URL").expect(
        "DATABASE_URL must point at an isolated, disposable PostgreSQL cluster \
         whose role can create databases",
    )
}

fn unique_name() -> String {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos() % 1_000_000_000_000);
    format!(
        "croffle_test_{}_{}_{nanos}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

/// Moves the clock of the test and its server on by `time`, once the server
/// has taken what the test sent. Else, on a busy machine, the pong of one step
/// could still wait there after the next, and the viewer count as silent.
pub async fn pass(time: Duration) {
    tokio::time::sleep(Duration::from_millis(5)).await;
    tokio::time::pause();
    tokio::time::advance(time).await;
    tokio::time::resume();
}

/// A database of one test, dropped by [`TestDb::drop_database`].
pub struct TestDb {
    name: String,
    url: url::Url,
}

impl TestDb {
    /// An empty database, for tests of migrations and of engine startup.
    pub async fn create() -> Self {
        let db = Self::unmade();
        let mut admin = admin_connection(&admin_url()).await;
        sqlx::raw_sql(AssertSqlSafe(format!(r#"CREATE DATABASE "{}""#, db.name)))
            .execute(&mut admin)
            .await
            .expect("create test database");
        admin.close().await.expect("close admin connection");
        db
    }

    /// A database with every migration applied.
    pub async fn migrated() -> Self {
        let db = Self::unmade();
        let cluster = PgConnectOptions::from_str(&admin_url()).expect("DATABASE_URL parses");
        test_database::create(&cluster, &db.name, db::migrator()).await;
        db
    }

    /// The name and URL of a database that does not exist yet.
    fn unmade() -> Self {
        let name = unique_name();
        let mut url = url::Url::parse(&admin_url()).expect("DATABASE_URL is a URL");
        let pairs: Vec<(String, String)> = url
            .query_pairs()
            .filter(|(key, _)| key != "dbname")
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect();
        url.query_pairs_mut()
            .clear()
            .extend_pairs(pairs)
            .append_pair("dbname", &name);
        Self { name, url }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn options(&self) -> PgConnectOptions {
        PgConnectOptions::from_str(self.url.as_str()).expect("test database URL parses")
    }

    /// Connection URL that carries a password, plus that password. A URL
    /// without one gets [`FAKE_PASSWORD`], which trust or peer
    /// authentication ignores.
    pub fn url_with_password(&self) -> (String, String) {
        let mut url = self.url.clone();
        if let Some(password) = url.password() {
            let password = password.to_owned();
            return (url.into(), password);
        }
        if url.host_str().is_none_or(str::is_empty) {
            url.set_host(Some("localhost")).expect("URL accepts a host");
        }
        url.set_password(Some(FAKE_PASSWORD))
            .expect("URL accepts a password");
        (url.into(), FAKE_PASSWORD.to_owned())
    }

    pub async fn pool(&self) -> PgPool {
        db::connect(self.options())
            .await
            .expect("connect to test database")
    }

    pub async fn drop_database(&self) {
        let mut admin = admin_connection(&admin_url()).await;
        sqlx::raw_sql(AssertSqlSafe(format!(
            r#"DROP DATABASE IF EXISTS "{}" WITH (FORCE)"#,
            self.name
        )))
        .execute(&mut admin)
        .await
        .expect("drop test database");
        admin.close().await.expect("close admin connection");
    }
}

async fn admin_connection(url: &str) -> PgConnection {
    let options = PgConnectOptions::from_str(url).expect("DATABASE_URL parses");
    PgConnection::connect_with(&options)
        .await
        .expect("connect to the test cluster through DATABASE_URL")
}

/// Options that can never connect: a Unix socket in a directory that does
/// not exist, with a placeholder password.
pub fn unreachable_options() -> PgConnectOptions {
    PgConnectOptions::new_without_pgpass()
        .socket("/nonexistent/croffle-test-socket-dir")
        .username("croffle_engine")
        .password(FAKE_PASSWORD)
        .database("croffle")
}

/// The engine's router served in-process on an ephemeral loopback port.
pub struct TestServer {
    addr: SocketAddr,
    stop: oneshot::Sender<()>,
    task: JoinHandle<std::io::Result<()>>,
}

impl TestServer {
    pub async fn start(pool: PgPool) -> Self {
        Self::serve(
            http::router(http::AppState::new(pool)),
            IngressPolicy::default(),
        )
        .await
    }

    /// Serves any `app` behind the real listener and `ingress` policy.
    pub async fn serve(app: Router, ingress: IngressPolicy) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral port");
        Self::on(listener, app, ingress)
    }

    /// Serve a port reserved before the engine came online.
    pub fn on(listener: TcpListener, app: Router, ingress: IngressPolicy) -> Self {
        let addr = listener.local_addr().expect("listener address");
        let (stop, stopped) = oneshot::channel::<()>();
        let task = tokio::spawn(server::serve(listener, app, ingress, async {
            // A dropped sender also stops the server.
            let _ = stopped.await;
        }));
        Self { addr, stop, task }
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub async fn stop(self) {
        // The receiver lives until the server stops, so this cannot fail
        // unless the server already exited; the join below reports that.
        let _ = self.stop.send(());
        self.task
            .await
            .expect("server task did not panic")
            .expect("server stopped cleanly");
    }
}

/// A parsed HTTP/1.1 response.
#[derive(Debug)]
pub struct RawResponse {
    pub status: u16,
    headers: Vec<(String, String)>,
    pub body: String,
    /// Binary domain data (images) or encoded RpcValue; raw HTTP body otherwise.
    pub bytes: Vec<u8>,
    /// Actual RpcReply default-browser availability, not a synthetic HTTP header.
    pub browser: bool,
    rpc: bool,
    upgrade_headers: Vec<(String, String)>,
}

impl RawResponse {
    pub fn is_rpc(&self) -> bool {
        self.rpc
    }

    /// Actual WebSocket upgrade metadata, never domain reply metadata.
    pub fn upgrade_header(&self, name: &str) -> Option<&str> {
        self.upgrade_headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    pub fn has_header_prefix(&self, prefix: &str) -> bool {
        self.headers.iter().any(|(key, _)| key.starts_with(prefix))
    }

    pub fn assert_security_headers(&self) {
        assert!(
            !self.rpc,
            "HTTP security assertions require raw_request, not RPC"
        );
        assert_eq!(self.header("cache-control"), Some("no-store"), "{self:?}");
        assert_eq!(
            self.header("x-content-type-options"),
            Some("nosniff"),
            "{self:?}"
        );
        assert_eq!(
            self.header("content-security-policy"),
            Some("default-src 'none'; frame-ancestors 'none'"),
            "{self:?}"
        );
        assert_eq!(
            self.header("referrer-policy"),
            Some("no-referrer"),
            "{self:?}"
        );
        assert!(!self.has_header_prefix("access-control-"), "{self:?}");
    }

    pub fn assert_json(&self, status: u16, body: &str) {
        assert_eq!(self.status, status, "{self:?}");
        assert_eq!(self.body, body, "{self:?}");
        if !self.rpc {
            assert_eq!(
                self.header("content-type"),
                Some("application/json"),
                "{self:?}"
            );
            self.assert_security_headers();
        }
    }
}

/// Sends `request` verbatim and reads the response until the server closes
/// the connection.
/// Waits until something in the database of `pool` waits for a lock of `held`.
pub async fn blocks(pool: &PgPool, held: &mut sqlx::Transaction<'_, sqlx::Postgres>) {
    let holder: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut **held)
        .await
        .expect("backend");
    let waiting = async {
        loop {
            let found: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT FROM pg_stat_activity \
                 WHERE datname = current_database() AND $1 = ANY (pg_blocking_pids(pid)))",
            )
            .bind(holder)
            .fetch_one(pool)
            .await
            .expect("waiting backends");
            if found {
                return;
            }
            tokio::task::yield_now().await;
        }
    };
    tokio::time::timeout(RESPONSE_TIMEOUT, waiting)
        .await
        .expect("nothing waits for the lock");
}

pub async fn send_raw(addr: SocketAddr, request: &[u8]) -> RawResponse {
    let mut stream = TcpStream::connect(addr).await.expect("connect to server");
    stream.write_all(request).await.expect("send request");
    let mut raw = Vec::new();
    tokio::time::timeout(RESPONSE_TIMEOUT, stream.read_to_end(&mut raw))
        .await
        .expect("server answered in time")
        .expect("read response");
    parse_response(&raw)
}

/// Resolves known paired fixture keys to real typed RPC; all other calls use HTTP.
pub async fn request(
    addr: SocketAddr,
    method: &str,
    target: &str,
    extra_headers: &[&str],
) -> RawResponse {
    if let Some(response) = domain::fixture(addr, method, target, extra_headers, "").await {
        return response;
    }
    raw_request(addr, method, target, extra_headers).await
}

/// Sends actual HTTP, including retired app paths, without fixture adaptation.
pub async fn raw_request(
    addr: SocketAddr,
    method: &str,
    target: &str,
    extra_headers: &[&str],
) -> RawResponse {
    let mut request =
        format!("{method} {target} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n");
    for header in extra_headers {
        request.push_str(header);
        request.push_str("\r\n");
    }
    request.push_str("\r\n");
    send_raw(addr, request.as_bytes()).await
}

/// Like [`request`], with a domain JSON fixture body.
pub async fn request_with_body(
    addr: SocketAddr,
    method: &str,
    target: &str,
    extra_headers: &[&str],
    body: &str,
) -> RawResponse {
    if let Some(response) = domain::fixture(addr, method, target, extra_headers, body).await {
        return response;
    }
    raw_request_with_body(addr, method, target, extra_headers, body).await
}

/// Like [`raw_request`], plus `body` with its actual HTTP `Content-Length`.
pub async fn raw_request_with_body(
    addr: SocketAddr,
    method: &str,
    target: &str,
    extra_headers: &[&str],
    body: &str,
) -> RawResponse {
    let mut request = format!(
        "{method} {target} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    for header in extra_headers {
        request.push_str(header);
        request.push_str("\r\n");
    }
    request.push_str("\r\n");
    request.push_str(body);
    send_raw(addr, request.as_bytes()).await
}

pub async fn get(addr: SocketAddr, target: &str) -> RawResponse {
    request(addr, "GET", target, &[]).await
}

/// Creates a bot with a device key and returns its primary session ID.
pub async fn create_bot(addr: SocketAddr, key: &str, name: &str) -> i64 {
    let response = request_with_body(
        addr,
        "POST",
        "/api/bots",
        &[
            "Content-Type: application/json",
            &format!("Authorization: Bearer {key}"),
        ],
        &json!({"name": name}).to_string(),
    )
    .await;
    assert_eq!(response.status, 201, "{response:?}");
    let created: Value = serde_json::from_str(&response.body).expect("created bot");
    created["session_id"].as_i64().expect("primary session ID")
}

fn parse_response(raw: &[u8]) -> RawResponse {
    let text = std::str::from_utf8(raw).expect("response is UTF-8");
    let (head, body) = text
        .split_once("\r\n\r\n")
        .expect("response has a complete head");
    let mut lines = head.split("\r\n");
    let status_line = lines.next().expect("response has a status line");
    let status = status_line
        .strip_prefix("HTTP/1.1 ")
        .and_then(|rest| rest.get(..3))
        .and_then(|code| code.parse().ok())
        .expect("status line is HTTP/1.1 with a numeric code");
    let headers = lines
        .map(|line| {
            let (name, value) = line.split_once(':').expect("header line has a colon");
            (name.trim().to_ascii_lowercase(), value.trim().to_owned())
        })
        .collect();
    RawResponse {
        status,
        headers,
        body: body.to_owned(),
        bytes: body.as_bytes().to_vec(),
        rpc: false,
        browser: false,
        upgrade_headers: Vec::new(),
    }
}

/// Asserts the state every engine startup must leave behind: each embedded
/// migration recorded exactly once and successfully in
/// `public._sqlx_migrations`, and the `croffle` schema owned by the
/// engine's role with no privileges for `PUBLIC`.
pub async fn assert_migrated(pool: &PgPool) {
    assert_migrated_through(pool, i64::MAX).await;
}

/// [`assert_migrated`] for a database migrated only up to and including
/// version `through`.
pub async fn assert_migrated_through(pool: &PgPool, through: i64) {
    assert_eq!(db::MIGRATIONS_TABLE, "public._sqlx_migrations");
    let recorded: Vec<(i64, bool, i64)> = sqlx::query_as(
        "SELECT version, success, count(*) OVER (PARTITION BY version) \
         FROM public._sqlx_migrations ORDER BY version",
    )
    .fetch_all(pool)
    .await
    .expect("read migration bookkeeping");
    let expected: Vec<(i64, bool, i64)> = db::migrator()
        .iter()
        .filter(|migration| migration.version <= through)
        .map(|migration| (migration.version, true, 1))
        .collect();
    assert!(
        expected.iter().any(|(version, ..)| *version == 1),
        "the first migration is embedded"
    );
    assert_eq!(recorded, expected, "each migration recorded once");

    let (owner, current_user, public_grants): (String, String, i64) = sqlx::query_as(
        "SELECT pg_get_userbyid(n.nspowner)::text, current_user::text, \
                (SELECT count(*) FROM aclexplode(coalesce(n.nspacl, acldefault('n', n.nspowner))) a \
                 WHERE a.grantee = 0) \
         FROM pg_namespace n WHERE n.nspname = 'croffle'",
    )
    .fetch_one(pool)
    .await
    .expect("the croffle schema exists");
    assert_eq!(owner, current_user, "the engine's role owns the schema");
    assert_eq!(public_grants, 0, "PUBLIC has no privileges on the schema");
}

/// Every user-visible catalog object outside the system schemas: schemas,
/// relations (tables, indexes, sequences, views, ...), functions, types,
/// extensions, and default privileges, one descriptive line each.
pub async fn catalog_objects(pool: &PgPool) -> BTreeSet<String> {
    let rows: Vec<String> = sqlx::query_scalar(
        "WITH ns AS ( \
             SELECT oid, nspname FROM pg_namespace \
             WHERE nspname NOT IN ('pg_catalog', 'information_schema') \
               AND nspname NOT LIKE 'pg\\_%' \
         ) \
         SELECT 'schema ' || nspname FROM ns \
         UNION ALL SELECT 'relation ' || ns.nspname || '.' || c.relname || ' ' || c.relkind::text \
             FROM pg_class c JOIN ns ON ns.oid = c.relnamespace \
         UNION ALL SELECT 'function ' || ns.nspname || '.' || p.proname \
             FROM pg_proc p JOIN ns ON ns.oid = p.pronamespace \
         UNION ALL SELECT 'type ' || ns.nspname || '.' || t.typname \
             FROM pg_type t JOIN ns ON ns.oid = t.typnamespace \
         UNION ALL SELECT 'extension ' || extname FROM pg_extension \
         UNION ALL SELECT 'default_acl ' || d.defaclobjtype::text || ' ' || coalesce(n.nspname, '-') \
             FROM pg_default_acl d LEFT JOIN pg_namespace n ON n.oid = d.defaclnamespace",
    )
    .fetch_all(pool)
    .await
    .expect("read catalog");
    rows.into_iter().collect()
}

/// The database clock as Unix epoch milliseconds, rounded down like the
/// device timestamps the engine takes from it, for bounding them.
pub async fn database_millis(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint")
        .fetch_one(pool)
        .await
        .expect("read the database clock")
}

/// The headers, as lower-case names and values, with which the trusted
/// proxy of [`Harness::behind_proxy`] forwards a request of `client`.
pub fn forwarded(client: IpAddr) -> [(&'static str, String); 2] {
    [
        ("x-croffle-proxy-key", FAKE_PROXY_KEY.to_owned()),
        ("x-forwarded-for", client.to_string()),
    ]
}

/// The private directory of a default browser's socket, which nobody serves
/// until [`BrowserHome::serve`].
pub struct BrowserHome(tempfile::TempDir);

impl Default for BrowserHome {
    fn default() -> Self {
        Self(tempfile::tempdir().expect("temporary directory"))
    }
}

impl BrowserHome {
    fn socket(&self) -> PathBuf {
        self.0.path().join("control.sock")
    }

    /// A hub whose default browser is the one served here.
    pub fn hub(&self) -> Hub {
        Hub::with_browser_socket(self.socket())
    }

    /// Starts the service, once per directory.
    pub fn serve(&self) -> BrowserService {
        self.served(NO_PINS)
    }

    /// The same for a browser that keeps a tab for each chat.
    pub fn serve_pins(&self) -> BrowserService {
        self.served(PINS)
    }

    fn served(&self, pins: &'static str) -> BrowserService {
        let listener = UnixListener::bind(self.socket()).expect("bind the browser socket");
        BrowserService { listener, pins }
    }
}

/// What a viewer of a browser is sent every 2 s, whatever happens.
pub const VIEWER_ALIVE: &str = r#"{"type":"alive"}"#;

/// The engine's default browser: a service at a Unix socket whose calls the
/// test answers. Once dropped, the socket refuses connections.
pub struct BrowserService {
    listener: UnixListener,
    /// What it answers to the question whether it takes a `pin`.
    pins: &'static str,
}

impl BrowserService {
    /// The next call; availability probes, which send nothing, are skipped.
    pub async fn next(&self) -> BrowserCall {
        tokio::time::timeout(RESPONSE_TIMEOUT, self.accept())
            .await
            .expect("browser call in time")
    }

    /// Expects that no call is waiting or comes soon.
    pub async fn idle(&self) {
        assert!(
            tokio::time::timeout(QUIET, self.accept()).await.is_err(),
            "no call reaches the default browser"
        );
    }

    /// [`BrowserService::next`] however long it takes.
    pub async fn accept(&self) -> BrowserCall {
        let call = self.accept_any().await;
        assert!(call.proxy.is_null(), "unexpected proxy");
        call
    }

    /// [`BrowserService::next`] of a bot that may have a proxy.
    pub async fn proxied(&self) -> BrowserCall {
        tokio::time::timeout(RESPONSE_TIMEOUT, self.accept_any())
            .await
            .expect("browser call in time")
    }

    /// Answers the next call of any kind, which must carry `proxy`, like a
    /// browser that does not know the field.
    pub async fn refuse(&self, proxy: &Value) {
        let (request, stream) = tokio::time::timeout(RESPONSE_TIMEOUT, self.read_any())
            .await
            .expect("browser call in time");
        assert_eq!(&request["params"]["arguments"]["proxy"], proxy);
        let error = json!({ "code": -32602, "message": "Invalid params" });
        let reply = json!({ "jsonrpc": "2.0", "id": 1, "error": error });
        send_browser(stream, &reply, &[]).await;
    }

    async fn accept_any(&self) -> BrowserCall {
        let (request, stream) = self.read_call().await;
        let arguments = &request["params"]["arguments"];
        let bot = arguments["bot_id"].as_i64().expect("bot ID");
        let action = arguments["action"].clone();
        let proxy = arguments["proxy"].clone();
        let mut expected = json!({ "bot_id": bot, "action": action });
        if !proxy.is_null() {
            expected["proxy"] = proxy.clone();
        }
        assert!(
            request
                == json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "tools/call",
                    "params": {
                        "name": "browser",
                        "arguments": expected,
                    },
                }),
            "unexpected browser call"
        );
        BrowserCall {
            bot,
            action,
            proxy,
            stream,
        }
    }

    /// A secure form uses a separate RPC, not a model-visible browser action.
    /// Never print its arguments on a mismatch.
    pub async fn submission(&self, arguments: &Value, failure: Option<&str>) {
        let stream = self.expect_submission(arguments).await;
        answer_browser(stream, failure.unwrap_or_default(), failure.is_some(), &[]).await;
    }

    /// The same for one that also asks to submit, which answers `outcome`.
    pub async fn submitted(&self, arguments: &Value, outcome: &str) {
        let stream = self.expect_submission(arguments).await;
        answer_browser(stream, outcome, false, &[]).await;
    }

    async fn expect_submission(&self, arguments: &Value) -> UnixStream {
        let (request, stream) = tokio::time::timeout(RESPONSE_TIMEOUT, self.read_call())
            .await
            .expect("secure form in time");
        assert!(
            request
                == json!({
                    "jsonrpc":"2.0", "id":1, "method":"tools/call",
                    "params":{"name":"submit_secrets", "arguments":arguments}
                }),
            "unexpected browser submission"
        );
        stream
    }

    /// The next request but for the question whether it takes a `pin`, which
    /// it answers by itself. That carries the proxy of the bot's next call.
    async fn read_call(&self) -> (Value, UnixStream) {
        let mut asked = Vec::new();
        loop {
            let (mut request, stream) = self.read_any().await;
            let arguments = &mut request["params"]["arguments"];
            let bot = arguments["bot_id"].clone();
            let proxy = arguments.get("proxy").cloned();
            if !asks_for_pins(&request) {
                let before = asked.iter().find(|(asking, _)| *asking == bot);
                assert!(
                    before.is_none_or(|(_, before)| *before == proxy),
                    "the question for pins had another proxy"
                );
                return (request, stream);
            }
            asked.push((bot, proxy));
            answer_browser(stream, self.pins, true, &[]).await;
        }
    }

    async fn read_any(&self) -> (Value, UnixStream) {
        loop {
            let (mut stream, _) = self.listener.accept().await.expect("accept a call");
            let len = match stream.read_u32().await {
                Ok(len) => usize::try_from(len).expect("request length"),
                Err(error) if error.kind() == ErrorKind::UnexpectedEof => continue,
                Err(error) => panic!("read a browser request: {error}"),
            };
            assert!(len <= MAX_BROWSER_REQUEST, "{len}");
            let mut request = vec![0; len];
            stream
                .read_exact(&mut request)
                .await
                .expect("read the whole request");
            let request: Value = serde_json::from_slice(&request).expect("request is JSON");
            return (request, stream);
        }
    }
}

/// What a browser from before `pin` answers to it.
pub const NO_PINS: &str = "unknown field in action";

/// What one that knows the field answers.
pub const PINS: &str = "pin must name the tabs of the chat that acts and those of others";

/// Whether the call `request` only asks if the browser takes a `pin`.
pub fn asks_for_pins(request: &Value) -> bool {
    let action = &request["params"]["arguments"]["action"];
    action.get("pin").is_some_and(Value::is_null)
}

/// One call of the default browser, which waits for its answer.
pub struct BrowserCall {
    pub bot: i64,
    pub action: Value,
    /// Null for none.
    pub proxy: Value,
    stream: UnixStream,
}

impl BrowserCall {
    /// Answers `text`, as a failure of the tool if `failed`, and `image`,
    /// empty for none.
    pub async fn answer(self, text: &str, failed: bool, image: &[u8]) {
        answer_browser(self.stream, text, failed, image).await;
    }
}

async fn answer_browser(stream: UnixStream, text: &str, failed: bool, image: &[u8]) {
    let reply = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "result": { "content": [{ "type": "text", "text": text }], "isError": failed },
    });
    send_browser(stream, &reply, image).await;
}

async fn send_browser(mut stream: UnixStream, reply: &Value, image: &[u8]) {
    let reply = reply.to_string();
    for part in [reply.as_bytes(), image] {
        let len = u32::try_from(part.len()).expect("answer length");
        stream.write_u32(len).await.expect("send length");
        stream.write_all(part).await.expect("send answer");
    }
}

/// A migrated test database served in-process.
pub struct Harness {
    pub db: TestDb,
    pub pool: PgPool,
    pub server: TestServer,
}

impl Harness {
    pub async fn start() -> Self {
        Self::serving(http::AppState::new).await
    }

    /// Like [`Harness::start`], with risky actions waiting for a device's
    /// decision.
    pub async fn manual() -> Self {
        Self::serving(|pool| {
            http::AppState::new(pool)
                .with_approval_mode(croffle_engine::config::ApprovalMode::Manual)
        })
        .await
    }

    async fn serving(state: impl FnOnce(PgPool) -> http::AppState) -> Self {
        let db = TestDb::migrated().await;
        let pool = db.pool().await;
        assert_migrated(&pool).await;
        let app = http::router(state(pool.clone()));
        let server = TestServer::serve(app, IngressPolicy::default()).await;
        Self { db, pool, server }
    }

    /// Like [`Harness::start`], behind a trusted proxy that may forward
    /// public clients, so requests can name documentation addresses with
    /// [`forwarded`].
    pub async fn behind_proxy() -> Self {
        let db = TestDb::migrated().await;
        let pool = db.pool().await;
        let policy = IngressPolicy::from_lookup(|name| {
            if name == PROXY_KEY {
                Some(OsString::from(FAKE_PROXY_KEY))
            } else if name == ALLOW_PUBLIC {
                Some(OsString::from("1"))
            } else {
                None
            }
        })
        .expect("valid ingress policy");
        let app = http::router(http::AppState::new(pool.clone()));
        let server = TestServer::serve(app, policy).await;
        Self { db, pool, server }
    }

    pub fn addr(&self) -> SocketAddr {
        self.server.addr()
    }

    pub async fn finish(self) {
        self.server.stop().await;
        self.pool.close().await;
        self.db.drop_database().await;
    }
}

/// Makes `turn` an automatic one, `depth` steps after `root`, as the launcher
/// records it (`croffle.turn_chains`).
pub async fn chained(pool: &PgPool, turn: i64, root: i64, depth: i16) {
    sqlx::query("INSERT INTO croffle.turn_chains (turn, root, depth) VALUES ($1, $2, $3)")
        .bind(turn)
        .bind(root)
        .bind(depth)
        .execute(pool)
        .await
        .expect("record the chain");
}

/// How many things the automatic turns of `root` started so far.
pub async fn begun(pool: &PgPool, root: i64) -> i32 {
    sqlx::query_scalar("SELECT started FROM croffle.chain_roots WHERE root = $1")
        .bind(root)
        .fetch_optional(pool)
        .await
        .expect("read the chain")
        .unwrap_or_default()
}

/// Sets what [`begun`] answers for `root`.
pub async fn spent(pool: &PgPool, root: i64, started: i32) {
    sqlx::query(
        "INSERT INTO croffle.chain_roots (root, started) VALUES ($1, $2) \
         ON CONFLICT (workspace_id, root) DO UPDATE SET started = EXCLUDED.started",
    )
    .bind(root)
    .bind(started)
    .execute(pool)
    .await
    .expect("spend the chain");
}

/// Waits until `count` connections to this database wait for a lock.
pub async fn blocked(pool: &PgPool, count: i64) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity \
             WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .fetch_one(pool)
        .await
        .expect("read waits");
        if waiting == count {
            return;
        }
        assert!(tokio::time::Instant::now() < deadline, "{waiting} wait");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}
