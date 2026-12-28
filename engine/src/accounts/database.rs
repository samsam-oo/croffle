//! Database names come only from server-generated directory IDs. A reserved
//! name alone never authorizes using a database: PostgreSQL also records
//! the immutable original and member IDs on it. A lost provisioned database
//! must be restored, not silently replaced with an empty one.

use std::sync::Arc;
use std::time::Duration;

use sqlx::postgres::PgPoolOptions;
use sqlx::{AssertSqlSafe, PgPool};

use crate::{Fault, db};

const PREFIX: &str = "croffle_user_";
// At most fifteen additional accounts plus ten primary connections.
const MAX_CONNECTIONS: u32 = 5;

pub(super) fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub(crate) fn member_id(pool: &PgPool) -> Option<String> {
    let options = pool.connect_options();
    let id = options.get_database()?.strip_prefix(PREFIX)?;
    valid_id(id).then(|| id.to_owned())
}

/// Never boot the listener or issue operator credentials against an
/// additional workspace's unused copy of the directory.
pub async fn check_primary(pool: &PgPool) -> Result<(), Fault> {
    let actual: String = sqlx::query_scalar("SELECT current_database()")
        .fetch_one(pool)
        .await?;
    if pool.connect_options().get_database() != Some(actual.as_str()) || member_id(pool).is_some() {
        return Err(Fault::Invalid);
    }
    Ok(())
}

pub(super) async fn open(control: &PgPool, id: &str, provisioned: bool) -> Result<PgPool, Fault> {
    let primary: String = sqlx::query_scalar("SELECT id FROM croffle.users WHERE is_primary")
        .fetch_one(control)
        .await?;
    // The only substitutions into DDL are constants and these two strictly
    // checked hex strings. Neither names nor handles can enter a statement.
    if !valid_id(id) || !valid_id(&primary) || id == primary {
        return Err(Fault::Invalid);
    }
    let name = format!("{PREFIX}{id}");
    let marker = format!("croffle:{primary}:{id}");
    let pending = format!("pending:{marker}");
    let existing: Option<(bool, bool, Option<String>)> = sqlx::query_as(
        "SELECT pg_get_userbyid(datdba) = current_user, datallowconn, \
                shobj_description(oid, 'pg_database') \
         FROM pg_database WHERE datname = $1 AND datname <> current_database()",
    )
    .bind(&name)
    .fetch_optional(control)
    .await?;
    let fresh = match existing {
        Some((true, true, Some(tag))) if tag == marker => false,
        Some((true, true, Some(tag))) if !provisioned && tag == pending => true,
        None | Some((true, false, None)) if !provisioned => {
            // CREATE DATABASE cannot be transactional. Keep it closed until
            // its ACL and binding are committed together. A crash in between
            // leaves a closed, empty database that this invitation can resume.
            if existing.is_none() {
                sqlx::query(AssertSqlSafe(format!(
                    "CREATE DATABASE {name} ALLOW_CONNECTIONS false"
                )))
                .execute(control)
                .await?;
            }
            let mut tx = control.begin().await?;
            for statement in [
                format!("REVOKE ALL ON DATABASE {name} FROM PUBLIC"),
                format!("COMMENT ON DATABASE {name} IS '{pending}'"),
                format!("ALTER DATABASE {name} ALLOW_CONNECTIONS true"),
            ] {
                sqlx::query(AssertSqlSafe(statement))
                    .execute(&mut *tx)
                    .await?;
            }
            tx.commit().await?;
            true
        }
        _ => return Err(Fault::Unavailable),
    };

    let options = control.connect_options().as_ref().clone().database(&name);
    let expected: Arc<str> = name.as_str().into();
    let pool = PgPoolOptions::new()
        .max_connections(MAX_CONNECTIONS)
        .acquire_timeout(Duration::from_secs(5))
        .max_lifetime(db::MAX_LIFETIME)
        .after_connect(move |connection, _| {
            let expected = Arc::clone(&expected);
            Box::pin(async move {
                // Reject proxies that ignore the startup database parameter.
                let correct: bool = sqlx::query_scalar("SELECT current_database() = $1")
                    .bind(expected.as_ref())
                    .fetch_one(connection)
                    .await?;
                if !correct {
                    return Err(sqlx::Error::Protocol("wrong workspace database".into()));
                }
                Ok(())
            })
        })
        .connect_with(options)
        .await?;
    if fresh {
        // A customized template may supply extensions, never app data.
        let empty: bool = sqlx::query_scalar(
            "SELECT to_regnamespace('croffle') IS NULL \
             AND to_regclass('public._sqlx_migrations') IS NULL",
        )
        .fetch_one(&pool)
        .await?;
        if !empty {
            return Err(Fault::Conflict);
        }
        sqlx::query(AssertSqlSafe(format!(
            "COMMENT ON DATABASE {name} IS '{marker}'"
        )))
        .execute(control)
        .await?;
    }
    db::migrate(&pool).await.map_err(|error| {
        tracing::error!(
            db.kind = error.kind(),
            db.sqlstate = error.sqlstate(),
            "workspace migration failed"
        );
        Fault::Unavailable
    })?;
    Ok(pool)
}
