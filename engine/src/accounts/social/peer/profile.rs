//! Public profiles only. A changed handle never rebinds a contact, and
//! a remote image gets the same bounded decoder as a paired-device edit.

use serde::{Deserialize, Serialize};
use sqlx::PgConnection;

use super::{Event, directory, valid_id};
use crate::{Fault, accounts, guard};

#[derive(Deserialize, Serialize, sqlx::FromRow)]
#[serde(deny_unknown_fields)]
pub(super) struct Profile {
    pub(super) id: String,
    pub(super) username: String,
    name: String,
    status: String,
    avatar: String,
    #[serde(skip)]
    pub(super) revision: i64,
}

impl Profile {
    pub(super) async fn local(db: &mut PgConnection, me: &str) -> Result<Self, Fault> {
        sqlx::query_as(
            "SELECT id, username, name, status, avatar, revision FROM croffle.users \
             WHERE id = $1 AND provisioned AND NOT suspended FOR NO KEY UPDATE",
        )
        .bind(me)
        .fetch_optional(db)
        .await?
        .ok_or(Fault::Forbidden)
    }

    /// Whether someone here still has a request, a friendship or an open chat
    /// with this ID under another domain. The new domain gets none of them.
    pub(super) async fn elsewhere(
        &self,
        db: &mut PgConnection,
        domain: &str,
    ) -> Result<bool, Fault> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM croffle.remote_people \
             WHERE id = $1 AND domain <> $2 AND croffle.remote_bound(id))",
        )
        .bind(&self.id)
        .bind(domain)
        .fetch_one(db)
        .await?)
    }

    pub(super) async fn save(&self, db: &mut PgConnection, domain: &str) -> Result<(), Fault> {
        if !valid_id(&self.id)
            || directory::username(&self.username)? != self.username
            || directory::display_name(&self.name)? != self.name
            || self.status.len() > 280
            || self.status.trim() != self.status
            || self.status.chars().any(char::is_control)
        {
            return Err(Fault::Invalid);
        }
        guard::check(&self.status)?;
        accounts::api::check_avatar(&self.avatar).await?;
        // An account no longer connected to anyone here may have changed
        // its name without telling us. Retire only its old handle, never
        // its identity, block or historical room memberships.
        sqlx::query(
            "UPDATE croffle.remote_people p SET current_handle = false \
             WHERE domain = $1 AND username = $2 AND id <> $3 AND current_handle \
               AND NOT EXISTS (SELECT FROM croffle.social_links WHERE peer = p.id)",
        )
        .bind(domain)
        .bind(&self.username)
        .bind(&self.id)
        .execute(&mut *db)
        .await?;
        let result = sqlx::query(
            "INSERT INTO croffle.remote_people AS p (id, domain, username, name, status, avatar) \
             VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT (workspace_id, id) DO UPDATE \
             SET domain = EXCLUDED.domain, username = EXCLUDED.username, name = EXCLUDED.name, \
                 status = EXCLUDED.status, avatar = EXCLUDED.avatar, current_handle = true \
             WHERE p.domain = EXCLUDED.domain OR NOT croffle.remote_bound(p.id)",
        )
        .bind(&self.id)
        .bind(domain)
        .bind(&self.username)
        .bind(&self.name)
        .bind(&self.status)
        .bind(&self.avatar)
        .execute(db)
        .await
        .map_err(directory::profile_error)?;
        if result.rows_affected() == 0 {
            return Err(Fault::Forbidden);
        }
        Ok(())
    }

    pub(super) async fn update(&self, db: &mut PgConnection, domain: &str) -> Result<(), Fault> {
        sqlx::query(
            "SELECT FROM croffle.remote_people p WHERE p.id = $1 AND p.domain = $2 \
             AND EXISTS (SELECT FROM croffle.social_links WHERE peer = p.id) FOR NO KEY UPDATE",
        )
        .bind(&self.id)
        .bind(domain)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(Fault::Forbidden)?;
        self.save(db, domain).await
    }

    pub(super) async fn current(&self, db: &mut PgConnection, domain: &str) -> Result<bool, Fault> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM croffle.users u WHERE id = $1 AND provisioned AND NOT suspended \
               AND username = $2 AND name = $3 AND status = $4 AND avatar = $5 \
               AND EXISTS (SELECT FROM croffle.social_links WHERE me = u.id AND domain = $6))",
        ).bind(&self.id).bind(&self.username).bind(&self.name).bind(&self.status).bind(&self.avatar)
            .bind(domain).fetch_one(db).await?)
    }
}

/// Drain only changed accounts. Leave one coalesced marker per blocked
/// domain, not an unbounded queue of old profiles and avatars.
pub(crate) async fn profiles(db: &mut PgConnection) -> Result<(), Fault> {
    sqlx::query("DELETE FROM croffle.social_requests WHERE expires <= now()")
        .execute(&mut *db)
        .await?;
    let changed: Vec<(String, Vec<String>)> = sqlx::query_as(
        "WITH dirty AS (DELETE FROM croffle.social_updates d USING croffle.federation_settings s \
         WHERE s.enabled AND NOT (d.domain = ANY(s.blocked)) \
           AND (cardinality(s.allowed) = 0 OR d.domain = ANY(s.allowed)) RETURNING d.me, d.domain) \
         SELECT me, array_agg(domain ORDER BY domain) FROM dirty d \
         WHERE EXISTS (SELECT FROM croffle.social_links l WHERE l.me = d.me AND l.domain = d.domain) \
         GROUP BY me",
    ).fetch_all(&mut *db).await?;
    for (me, domains) in changed {
        let Some(profile) = sqlx::query_as::<_, Profile>(
            "SELECT id, username, name, status, avatar, revision FROM croffle.users \
             WHERE id = $1 AND provisioned AND NOT suspended",
        )
        .bind(&me)
        .fetch_optional(&mut *db)
        .await?
        else {
            continue;
        };
        let event = Event::Profile { profile };
        for domain in domains {
            event.send(db, &domain).await?;
        }
    }
    Ok(())
}
