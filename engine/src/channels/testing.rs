//! What the SQL tests below [`crate::channels`] share: a migrated database
//! of their own in the cluster of `DATABASE_URL`, and paired devices.

use std::net::IpAddr;
use std::str::FromStr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use sqlx::postgres::PgConnectOptions;
use sqlx::{AssertSqlSafe, Connection, PgConnection, PgPool};

use crate::auth::{Auth, Kind};
use crate::db;

pub(crate) struct Database {
    cluster: PgConnectOptions,
    name: String,
    pub(crate) pool: PgPool,
}

impl Database {
    pub(crate) async fn create() -> Self {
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

    pub(crate) async fn drop(self) {
        self.pool.close().await;
        let drop = format!(r#"DROP DATABASE IF EXISTS "{}" WITH (FORCE)"#, self.name);
        administer(&self.cluster, drop).await;
    }

    /// The ID of a new active device.
    pub(crate) async fn pair(&self) -> i64 {
        let auth = Auth::new(self.pool.clone());
        let token = auth.issue(Kind::Device).await.expect("issue a token");
        auth.redeem(&token, Kind::Device, IpAddr::from([127, 0, 0, 1]))
            .await
            .expect("pair a device")
            .id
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
