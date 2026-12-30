//! Migrated databases for the tests of this crate and, by path, for its
//! integration tests.
//!
//! Replaying every migration takes about a second, copying a migrated
//! database a fraction of that. So the first test that needs one leaves a
//! template in the cluster of `DATABASE_URL`, and every test copies it. The
//! name of the template is a hash of the migrations: later runs and other
//! test processes share it, and changed migrations get another.

use sha2::{Digest, Sha256};
use sqlx::migrate::Migrator;
use sqlx::postgres::PgConnectOptions;
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tokio::sync::OnceCell;

/// What migrations generate rather than state: the IDs of the first account
/// and of the next workspace, which scopes its rows in the shared schema, and the
/// age of the first document. A copy gets its own, as if just migrated. The
/// triggers would refuse a new account ID and end the setup of the owner.
const RENEW: &str = "
    BEGIN;
    SELECT set_config('croffle.workspace', 'primary', true);
    ALTER TABLE croffle.users DISABLE TRIGGER USER;
    WITH account AS (
        UPDATE croffle.users SET id = DEFAULT, route = DEFAULT RETURNING id
    ), principal AS (
        UPDATE croffle.social_principals SET id = (SELECT id FROM account)
    ), setup AS (
        UPDATE croffle.owner_setup SET owner_id = (SELECT id FROM account)
    )
    UPDATE croffle.member_setup SET id = DEFAULT;
    ALTER TABLE croffle.users ENABLE TRIGGER USER;
    UPDATE croffle.documents SET created_at = DEFAULT, updated_at = DEFAULT;
    COMMIT;
";

/// Creates the database `name` in `cluster` with all of `migrations` applied.
pub(crate) async fn create(cluster: &PgConnectOptions, name: &str, migrations: Migrator) {
    // Only the name outlives the test that gets here first: a connection
    // would belong to the runtime of that test.
    static TEMPLATE: OnceCell<String> = OnceCell::const_new();
    let template = TEMPLATE.get_or_init(|| prepare(cluster, &migrations)).await;

    let mut admin = connect(cluster).await;
    let copy = format!(r#"CREATE DATABASE "{name}" TEMPLATE "{template}""#);
    execute(&mut admin, copy).await;
    close(admin).await;

    let mut copy = connect(&cluster.clone().database(name)).await;
    execute(&mut copy, RENEW.to_owned()).await;
    close(copy).await;
}

/// The name of the template with all of `migrations`, built unless the
/// cluster has it.
async fn prepare(cluster: &PgConnectOptions, migrations: &Migrator) -> String {
    let mut hash = Sha256::new();
    for migration in migrations.iter() {
        hash.update(migration.version.to_be_bytes());
        hash.update(&migration.checksum);
    }
    let template = format!(
        "croffle_test_template_{}",
        hex::encode(&hash.finalize()[..16])
    );

    // One process builds and the others wait. The lock ends with the
    // connection, so also when the process is killed.
    let mut admin = connect(cluster).await;
    sqlx::query("SELECT pg_advisory_lock(hashtextextended($1, 0))")
        .bind(&template)
        .execute(&mut admin)
        .await
        .expect("lock the template database");
    let ready: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT FROM pg_database WHERE datname = $1)")
            .bind(&template)
            .fetch_one(&mut admin)
            .await
            .expect("look for the template database");
    if !ready {
        // It gets its name last, so a run killed before leaves no template,
        // only a database that the next one replaces.
        let build = format!("{template}_build");
        let drop = format!(r#"DROP DATABASE IF EXISTS "{build}" WITH (FORCE)"#);
        execute(&mut admin, drop).await;
        execute(&mut admin, format!(r#"CREATE DATABASE "{build}""#)).await;
        let mut database = connect(&cluster.clone().database(&build)).await;
        migrations
            .run(&mut database)
            .await
            .expect("migrate the template database");
        close(database).await;
        // PostgreSQL copies only a database that nobody is connected to.
        let refuse = format!(r#"ALTER DATABASE "{build}" ALLOW_CONNECTIONS false"#);
        execute(&mut admin, refuse).await;
        let publish = format!(r#"ALTER DATABASE "{build}" RENAME TO "{template}""#);
        execute(&mut admin, publish).await;
    }
    close(admin).await;
    template
}

async fn connect(options: &PgConnectOptions) -> PgConnection {
    PgConnection::connect_with(options)
        .await
        .expect("connect to the test cluster through DATABASE_URL")
}

async fn execute(connection: &mut PgConnection, statements: String) {
    sqlx::raw_sql(AssertSqlSafe(statements))
        .execute(connection)
        .await
        .expect("prepare a test database");
}

async fn close(connection: PgConnection) {
    connection
        .close()
        .await
        .expect("close the connection to the test cluster");
}
