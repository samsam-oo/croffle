//! Live smoke check of semantic document search with the real local model.
//!
//! Not part of the quality gate, which runs on plain PostgreSQL without
//! network or model: run it explicitly against
//!
//! - `DATABASE_URL`: a disposable PostgreSQL cluster with pgvector whose
//!   role is a superuser (so migration 0015 enables `vector`) and may create
//!   databases;
//! - `CROFFLE_EMBEDDING_URL`: a Text Embeddings Inference server for
//!   `intfloat/multilingual-e5-small` on a loopback or private address,
//!   which the engine reads itself.
//!
//! For example (the model is downloaded on the server's first start):
//!
//! ```text
//! docker run -d --rm --name croffle-smoke-pg -e POSTGRES_PASSWORD=smoke \
//!   -p 127.0.0.1:55432:5432 pgvector/pgvector:0.8.1-pg18
//! docker run -d --rm --name croffle-smoke-tei -p 127.0.0.1:58080:80 \
//!   ghcr.io/huggingface/text-embeddings-inference:cpu-1.9.4 \
//!   --model-id intfloat/multilingual-e5-small \
//!   --revision 614241f622f53c4eeff9890bdc4f31cfecc418b3 --pooling mean
//! DATABASE_URL='postgres://postgres:smoke@127.0.0.1:55432/postgres' \
//! CROFFLE_EMBEDDING_URL='http://127.0.0.1:58080' \
//!   cargo run -p croffle-engine --example semantic_search
//! docker stop croffle-smoke-pg croffle-smoke-tei
//! ```
//!
//! It creates its own database, serves the engine in-process on a loopback
//! port, runs the indexing worker, drives `POST /api/documents` as a paired
//! device, drops the database again, and exits non-zero on the first failed
//! check: cross-language semantic ranking (English questions find a Korean
//! note and the reverse), bot isolation, hybrid ranking beyond keywords,
//! filters and archived documents applied to semantic candidates before
//! paging, and passages replaced on edit so old text is never served.

use std::str::FromStr;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use croffle_engine::auth::{Auth, Kind};
use croffle_engine::db::PgPool;
use croffle_engine::ingress::IngressPolicy;
use croffle_engine::{db, documents, http, outbound, server};
use serde_json::{Value, json};
use sqlx::postgres::PgConnectOptions;
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tokio::net::TcpListener;

/// Longest wait for the worker to embed every passage.
const INDEX_DEADLINE: Duration = Duration::from_secs(300);

#[tokio::main]
async fn main() {
    assert!(
        std::env::var_os("CROFFLE_EMBEDDING_URL").is_some(),
        "CROFFLE_EMBEDDING_URL must name the local multilingual-e5-small server"
    );
    let admin = PgConnectOptions::from_str(
        &std::env::var("DATABASE_URL").expect("DATABASE_URL names a disposable pgvector cluster"),
    )
    .expect("DATABASE_URL parses");
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let name = format!("croffle_smoke_{}_{nanos}", std::process::id());
    admin_sql(&admin, &format!(r#"CREATE DATABASE "{name}""#)).await;

    let outcome = tokio::spawn(run(admin.clone().database(&name))).await;
    admin_sql(
        &admin,
        &format!(r#"DROP DATABASE IF EXISTS "{name}" WITH (FORCE)"#),
    )
    .await;
    if outcome.is_err() {
        // The panic hook already printed the failed check.
        std::process::exit(1);
    }
    println!("semantic search smoke check passed");
}

async fn admin_sql(options: &PgConnectOptions, sql: &str) {
    let mut admin = PgConnection::connect_with(options)
        .await
        .expect("connect through DATABASE_URL");
    sqlx::raw_sql(AssertSqlSafe(sql.to_owned()))
        .execute(&mut admin)
        .await
        .expect("administer the smoke database");
    admin.close().await.expect("close admin connection");
}

/// The engine served in-process, and one paired device's key.
struct Engine {
    pool: PgPool,
    client: reqwest::Client,
    base: String,
    key: String,
}

impl Engine {
    async fn send(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<&Value>,
    ) -> (u16, Value) {
        let mut request = self.client.request(method, format!("{}{path}", self.base));
        if !self.key.is_empty() {
            request = request.bearer_auth(&self.key);
        }
        if let Some(body) = body {
            request = request.json(body);
        }
        let response = request.send().await.expect("engine answers");
        let status = response.status().as_u16();
        let body = response.json().await.expect("JSON answer");
        (status, body)
    }

    async fn create_bot(&self, name: &str) -> i64 {
        let (status, created) = self
            .send(
                reqwest::Method::POST,
                "/api/bots",
                Some(&json!({ "name": name })),
            )
            .await;
        assert_eq!(status, 201, "{created}");
        sqlx::query_scalar("SELECT bot_id FROM croffle.sessions WHERE id = $1")
            .bind(created["session_id"].as_i64().expect("session id"))
            .fetch_one(&self.pool)
            .await
            .expect("bot of the new session")
    }

    async fn ok(&self, bot: i64, mut request: Value) -> Value {
        request["bot_id"] = json!(bot);
        let (status, body) = self
            .send(reqwest::Method::POST, "/api/documents", Some(&request))
            .await;
        assert_eq!(status, 200, "{request}: {body}");
        body
    }

    async fn create(&self, bot: i64, mut fields: Value) -> i64 {
        fields["op"] = json!("create");
        id(&self.ok(bot, fields).await)
    }

    async fn search(&self, bot: i64, mut fields: Value) -> Value {
        fields["op"] = json!("search");
        self.ok(bot, fields).await
    }

    /// Waits until the worker has embedded every passage.
    async fn indexed(&self) {
        let deadline = Instant::now() + INDEX_DEADLINE;
        loop {
            let pending: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM croffle.document_chunks WHERE embedding IS NULL",
            )
            .fetch_one(&self.pool)
            .await
            .expect("count unembedded passages");
            if pending == 0 {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "{pending} passages still unembedded"
            );
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }
}

fn id(document: &Value) -> i64 {
    document["id"].as_i64().expect("document id")
}

fn hits(found: &Value) -> Vec<i64> {
    found["results"]
        .as_array()
        .expect("results array")
        .iter()
        .map(id)
        .collect()
}

async fn run(options: PgConnectOptions) {
    let admin = db::connect(options)
        .await
        .expect("connect to smoke database");
    db::migrate(&admin).await.expect("migrate smoke database");
    let pool = db::runtime(&admin).await.expect("connect to smoke runtime");
    admin.close().await;
    let vector: i64 =
        sqlx::query_scalar("SELECT count(*) FROM pg_extension WHERE extname = 'vector'")
            .fetch_one(&pool)
            .await
            .expect("read extensions");
    assert_eq!(
        vector, 1,
        "pgvector is enabled: DATABASE_URL needs a superuser on a pgvector cluster"
    );

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback port");
    let base = format!("http://{}", listener.local_addr().expect("local address"));
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let serving = tokio::spawn(server::serve(
        listener,
        http::router(http::AppState::new(pool.clone())),
        IngressPolicy::default(),
        async {
            let _ = stopped.await;
        },
    ));
    let worker = tokio::spawn(documents::index(pool.clone()));

    let mut engine = Engine {
        pool: pool.clone(),
        client: outbound::client().expect("HTTP client"),
        base,
        key: String::new(),
    };
    let token = Auth::new(pool.clone())
        .issue(Kind::Device)
        .await
        .expect("issue a pairing token");
    let (status, paired) = engine
        .send(
            reqwest::Method::POST,
            "/api/pair",
            Some(&json!({ "token": token, "kind": "device" })),
        )
        .await;
    assert_eq!(status, 200, "pairing failed");
    engine.key = paired["key"].as_str().expect("device key").to_owned();

    checks(&engine).await;

    worker.abort();
    let _ = worker.await;
    let _ = stop.send(());
    serving
        .await
        .expect("server task did not panic")
        .expect("server stopped cleanly");
    pool.close().await;
}

async fn checks(engine: &Engine) {
    let (status, bots) = engine.send(reqwest::Method::GET, "/api/bots", None).await;
    assert_eq!(status, 200, "{bots}");
    assert_eq!(bots, json!([]), "the fresh account has bots");
    let bot = engine.create_bot("Research").await;
    let other = engine.create_bot("Other").await;

    let garden = engine
        .create(
            bot,
            json!({
                "title": "정원 가꾸기",
                "content": "봄에는 토마토와 상추 모종을 심고 매일 아침 물을 준다. 잡초는 주말마다 뽑는다.",
                "tags": ["home"],
            }),
        )
        .await;
    let failover = engine
        .create(
            bot,
            json!({
                "title": "Database failover",
                "content": "When the primary PostgreSQL server fails, promote the replica and repoint the connection pool.",
                "tags": ["work"],
            }),
        )
        .await;
    let lunch = engine
        .create(
            bot,
            json!({
                "title": "Team lunch",
                "content": "Friday lunch is at the noodle restaurant next to the office.",
                "tags": ["work"],
            }),
        )
        .await;
    let foreign = engine
        .create(
            other,
            json!({
                "title": "Vegetable garden",
                "content": "Grow vegetables: water the tomato plants every morning.",
            }),
        )
        .await;
    engine.indexed().await;

    let semantic = json!("semantic");
    // English questions find the Korean note, Korean ones the English note,
    // with no shared keyword; the other bot's note never shows.
    for (q, expected) in [
        ("how do I grow vegetables in my backyard", garden),
        ("데이터베이스 서버 장애 복구 방법", failover),
        ("where do we eat together this week", lunch),
    ] {
        let found = engine
            .search(bot, json!({ "q": q, "mode": semantic }))
            .await;
        assert_eq!(found["mode"], "semantic", "{found}");
        assert_eq!(found["semantic"], "ok", "{found}");
        let ranked = hits(&found);
        assert_eq!(ranked.first(), Some(&expected), "{q}: {found}");
        assert!(!ranked.contains(&foreign), "{q}: {found}");
        let top = &found["results"][0];
        assert!(
            top["similarity"].as_f64().is_some_and(|s| s > 0.0),
            "{found}"
        );
        assert!(
            top["snippet"].as_str().is_some_and(|s| !s.is_empty()),
            "{found}"
        );
    }

    // Hybrid finds by meaning what keywords alone miss.
    let q = "vegetable gardening";
    let keyword = engine
        .search(bot, json!({ "q": q, "mode": "keyword" }))
        .await;
    assert!(!hits(&keyword).contains(&garden), "{keyword}");
    let hybrid = engine.search(bot, json!({ "q": q })).await;
    assert_eq!(hybrid["mode"], "hybrid", "{hybrid}");
    assert_eq!(hybrid["semantic"], "ok", "{hybrid}");
    assert_eq!(hits(&hybrid).first(), Some(&garden), "{hybrid}");

    // Filters apply to semantic candidates before paging.
    let found = engine
        .search(bot, json!({ "q": q, "mode": semantic, "tags": ["work"] }))
        .await;
    assert!(!hits(&found).contains(&garden), "{found}");
    assert_eq!(
        found["total"],
        found["results"].as_array().map_or(0, Vec::len),
        "{found}"
    );
    let found = engine
        .search(
            bot,
            json!({ "q": q, "mode": semantic, "tags": ["home"], "limit": 1 }),
        )
        .await;
    assert_eq!(hits(&found), [garden], "{found}");
    assert_eq!(found["total"], 1, "{found}");
    engine
        .ok(
            bot,
            json!({ "op": "edit", "id": lunch, "version": 1, "status": "archived" }),
        )
        .await;
    let found = engine
        .search(
            bot,
            json!({ "q": "noodle restaurant lunch", "mode": semantic }),
        )
        .await;
    assert!(!hits(&found).contains(&lunch), "{found}");

    // Edited content replaces its passages; the old text is never served,
    // not even before the new passages are embedded.
    engine
        .ok(
            bot,
            json!({
                "op": "edit",
                "id": garden,
                "version": 1,
                "title": "자동차 정비",
                "content": "엔진 오일은 만 킬로미터마다 교환하고 타이어 공기압을 매달 점검한다.",
            }),
        )
        .await;
    let stale: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.document_chunks \
         WHERE document_id = $1 AND content LIKE '%토마토%'",
    )
    .bind(garden)
    .fetch_one(&engine.pool)
    .await
    .expect("count stale passages");
    assert_eq!(stale, 0, "old passages remain");
    for found in [
        engine
            .search(
                bot,
                json!({ "q": "how do I grow vegetables in my backyard", "mode": semantic }),
            )
            .await,
        engine.search(bot, json!({ "q": "토마토" })).await,
    ] {
        assert!(!found.to_string().contains("토마토"), "{found}");
    }
    engine.indexed().await;
    let found = engine
        .search(
            bot,
            json!({ "q": "how often should I change my car's engine oil", "mode": semantic }),
        )
        .await;
    assert_eq!(hits(&found).first(), Some(&garden), "{found}");
    assert!(
        found["results"][0]["snippet"]
            .as_str()
            .is_some_and(|snippet| snippet.contains("오일")),
        "{found}"
    );
}
