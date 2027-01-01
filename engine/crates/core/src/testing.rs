//! What the SQL tests of the engine crates share: a migrated database of
//! their own in the cluster of `DATABASE_URL`, and paired devices.

use std::net::IpAddr;
use std::path::Path;
use std::process::Command;
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use sqlx::postgres::PgConnectOptions;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use crate::auth::{Auth, Kind};
use crate::db::PgPool;
use crate::{db, test_database};

static OFFLINE: AtomicBool = AtomicBool::new(false);

/// From now on this process reaches no chat platform or integration provider
/// but the loopback mocks its tests name. Unit tests only: an engine that
/// merely was built with the `testing` feature behaves like any other.
pub fn go_offline() {
    OFFLINE.store(true, Ordering::Relaxed);
}

pub fn offline() -> bool {
    OFFLINE.load(Ordering::Relaxed)
}

/// Writes the script `text` as the program `path`. Another process writes it:
/// a file this one had open for writing may still be open in a child another
/// test just forked, and nobody can run it until that one is its own program.
pub fn program(path: &Path, text: &str) {
    let source = path.with_extension("source");
    std::fs::write(&source, text).expect("write a fake program");
    let installed = Command::new("install")
        .args(["-m", "755"])
        .args([source.as_path(), path])
        .status()
        .expect("install runs");
    assert!(installed.success());
    std::fs::remove_file(&source).expect("remove the source");
}

pub struct Database {
    cluster: PgConnectOptions,
    name: String,
    pub pool: PgPool,
}

impl Database {
    pub async fn create() -> Self {
        go_offline();
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let url = std::env::var("DATABASE_URL").expect(
            "DATABASE_URL must point at an isolated, disposable PostgreSQL cluster whose role \
             can create databases",
        );
        let cluster = PgConnectOptions::from_str(&url).expect("DATABASE_URL parses");
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        let name = format!(
            "croffle_test_channels_{}_{nanos}_{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        test_database::create(&cluster, &name, db::migrator()).await;
        let pool = db::connect(cluster.clone().database(&name))
            .await
            .expect("connect to the test database");
        Self {
            cluster,
            name,
            pool,
        }
    }

    pub async fn drop(self) {
        self.pool.close().await;
        let drop = format!(r#"DROP DATABASE IF EXISTS "{}" WITH (FORCE)"#, self.name);
        administer(&self.cluster, drop).await;
    }

    /// The ID of a new active device.
    pub async fn pair(&self) -> i64 {
        let auth = Auth::new(self.pool.clone());
        let token = auth.issue(Kind::Device).await.expect("issue a token");
        auth.redeem(&token, Kind::Device, IpAddr::from([127, 0, 0, 1]))
            .await
            .expect("pair a device")
            .id
    }

    /// The IDs of a new bot of `device` and of its own chat.
    pub async fn chat(&self, device: i64, name: &str) -> (i64, i64) {
        chat(&self.pool, device, name).await
    }
}

/// The IDs of a new bot of `device` and of its own chat.
pub async fn chat(pool: &PgPool, device: i64, name: &str) -> (i64, i64) {
    let bot = sqlx::query_scalar(
        "INSERT INTO croffle.bots (name, created_by) VALUES ($1, $2) RETURNING id",
    )
    .bind(name)
    .bind(device)
    .fetch_one(pool)
    .await
    .expect("add a bot");
    let session = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary) VALUES ($1, true) RETURNING id",
    )
    .bind(bot)
    .fetch_one(pool)
    .await
    .expect("add its chat");
    (bot, session)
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
