//! Workspaces share one schema and runtime pool. Only a directory-published,
//! imported account or the single pending setup slot can open a member scope.

use crate::Fault;
use crate::db::PgPool;

pub(super) fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub(crate) fn member_id(pool: &PgPool) -> Option<String> {
    pool.member_id().map(str::to_owned)
}

/// Never boot a listener or issue operator credentials against a member scope
/// or legacy member database. This runs before migrations, even on first boot.
/// `db::runtime` checks import completion after the directory exists.
pub async fn check_primary(pool: &PgPool) -> Result<(), Fault> {
    let actual: String = sqlx::query_scalar("SELECT current_database()")
        .fetch_one(pool)
        .await?;
    if pool.connect_options().get_database() != Some(actual.as_str())
        || pool.member_id().is_some()
        || actual.strip_prefix("croffle_user_").is_some_and(valid_id)
    {
        return Err(Fault::Invalid);
    }
    Ok(())
}

pub(super) async fn open(control: &PgPool, id: &str, provisioned: bool) -> Result<PgPool, Fault> {
    let primary: String = sqlx::query_scalar("SELECT id FROM croffle.users WHERE is_primary")
        .fetch_one(control)
        .await?;
    if !valid_id(id) || !valid_id(&primary) || id == primary {
        return Err(Fault::Invalid);
    }
    let allowed: bool = if provisioned {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM croffle.users \
             WHERE id = $1 AND NOT is_primary AND provisioned AND workspace_imported)",
        )
        .bind(id)
        .fetch_one(control)
        .await?
    } else {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM croffle.member_setup WHERE id = $1) \
             AND NOT EXISTS (SELECT 1 FROM croffle.users WHERE id = $1)",
        )
        .bind(id)
        .fetch_one(control)
        .await?
    };
    if !allowed {
        return Err(Fault::Unavailable);
    }
    let pool = control.workspace(id);
    if !provisioned {
        seed(&pool).await?;
    }
    Ok(pool)
}

/// The rows an empty database acquired from migrations, without copying any
/// primary account data, preferences, credentials or setup links. Retrying an
/// interrupted setup preserves the same fresh workspace and its defaults.
async fn seed(pool: &PgPool) -> Result<(), Fault> {
    let mut tx = pool.begin().await?;
    for statement in [
        "INSERT INTO croffle.documents (bot_id, title) VALUES (NULL, 'USER') \
         ON CONFLICT DO NOTHING",
        "INSERT INTO croffle.users (username, name, role, is_primary, provisioned) \
         VALUES ('owner', 'Owner', 'owner', true, true) \
         ON CONFLICT (workspace_id, username) DO NOTHING",
        "INSERT INTO croffle.inbox_version DEFAULT VALUES ON CONFLICT DO NOTHING",
        "INSERT INTO croffle.member_setup DEFAULT VALUES ON CONFLICT DO NOTHING",
        "INSERT INTO croffle.federation_settings DEFAULT VALUES ON CONFLICT DO NOTHING",
        "INSERT INTO croffle.vault_control DEFAULT VALUES ON CONFLICT DO NOTHING",
        "INSERT INTO croffle.vault_key (singleton, version, salt) VALUES (true, 1, '') \
         ON CONFLICT DO NOTHING",
        "INSERT INTO croffle.phone_alerts DEFAULT VALUES ON CONFLICT DO NOTHING",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(statement))
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}
