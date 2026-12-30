//! Parent channels with retained activity, newest first. A history grant
//! alone reveals only where croffle itself posted, not who spoke there.

use crate::db::PgPool;

use crate::Fault;
use crate::channels::conversation::readable;
use crate::channels::registry::Connection;

const LIMIT: usize = 20;
const BATCH: i64 = 64;

/// As for `recent`, the conversation key identifies direct messages even
/// on Discord. Slack's G IDs can also be group DMs; only the platform can
/// identify private channels among them. Never select text or thread IDs.
const ACTIVITY: &str = "\
    SELECT id, room, CASE WHEN bot_id IS NULL THEN author END AS sender, \
        external_bot, webhook, CASE WHEN conversation_id IS NULL AND bot_id IS NULL \
            THEN extract(epoch FROM now() - created_at)::float8 END AS background_age \
    FROM croffle.channel_history \
    WHERE connection_id = $1 AND expires_at > now() AND ($2 OR bot_id IS NOT NULL) \
        AND (NOT $3 OR starts_with(room, 'C')) \
        AND room NOT IN (SELECT split_part(key, ' ', 2) FROM croffle.channel_conversations \
            WHERE connection_id = $1 AND starts_with(key, 'dm ')) \
        AND ($4::bigint IS NULL OR id < $4) AND room <> ALL($5::text[]) \
    ORDER BY id DESC LIMIT $6";

#[derive(sqlx::FromRow)]
struct Activity {
    id: i64,
    room: String,
    sender: Option<String>,
    external_bot: bool,
    webhook: bool,
    background_age: Option<f64>,
}

impl Activity {
    fn visible(&self, c: &Connection) -> bool {
        let rules = c.config.rules_for(&self.room);
        c.config.allows_room(&self.room)
            && (!self.external_bot || rules.read_bots)
            && (!self.webhook || rules.read_webhooks)
            && self.sender.as_deref().is_none_or(|id| readable(c, id))
            && self
                .background_age
                .is_none_or(|age| age < f64::from(rules.retention))
    }
}

/// Apply the current policy before counting a room. Even a full batch of
/// hidden messages or posts in a single busy room must not hide older rooms.
pub(crate) async fn rooms(
    pool: &PgPool,
    c: &Connection,
    answering: bool,
) -> Result<Vec<String>, Fault> {
    let mut found = Vec::new();
    let mut before = None;
    loop {
        let batch: Vec<Activity> = sqlx::query_as(ACTIVITY)
            .bind(&c.id)
            .bind(answering)
            .bind(c.config.provider == "slack")
            .bind(before)
            .bind(&found)
            .bind(BATCH)
            .fetch_all(pool)
            .await?;
        let last = batch.len() < BATCH as usize;
        for row in batch {
            before = Some(row.id);
            if !found.contains(&row.room) && row.visible(c) {
                found.push(row.room);
                if found.len() == LIMIT {
                    return Ok(found);
                }
            }
        }
        if last {
            return Ok(found);
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use sqlx::types::Json;

    use super::*;
    use crate::channels::registry;
    use crate::channels::testing::Database;

    async fn connection(db: &Database, provider: &str) -> Connection {
        let sponsor = db.pair().await;
        let owner: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.bots (name, created_by) VALUES ('owner', $1) RETURNING id",
        )
        .bind(sponsor)
        .fetch_one(&db.pool)
        .await
        .expect("add a bot");
        let config = json!({
            "name": "Team", "provider": provider, "enabled": true, "owner": owner,
            "all_rooms": true, "all_users": true, "rules": {"retention": 600},
        });
        let id = "a".repeat(32);
        sqlx::query(
            "INSERT INTO croffle.channel_connections (id, sponsor, identity, generation, config) \
             VALUES ($1, $2, '900', repeat('b', 64), $3)",
        )
        .bind(&id)
        .bind(sponsor)
        .bind(Json(config))
        .execute(&db.pool)
        .await
        .expect("store the connection");
        registry::get(&db.pool, &id).await.expect("connection")
    }

    #[tokio::test]
    async fn grants_and_current_rules_filter_activity_before_ordering_rooms() {
        let db = Database::create().await;
        let mut c = connection(&db, "discord").await;
        let pool = &db.pool;
        sqlx::query(
            "WITH chat AS (INSERT INTO croffle.sessions (bot_id, is_primary, title, channel_only) \
                 VALUES ($2, false, 'Direct message', true) RETURNING id) \
             INSERT INTO croffle.channel_conversations (connection_id, bot_id, key, session_id) \
             SELECT $1, $2, 'dm 500 7', id FROM chat",
        )
        .bind(&c.id)
        .bind(c.config.owner)
        .execute(pool)
        .await
        .expect("direct conversation");
        sqlx::query(
            "INSERT INTO croffle.channel_history \
                (connection_id, room, message_id, thread, author, bot_id, text, created_at, \
                 expires_at, external_bot, webhook, conversation_id) \
             SELECT $1, room, n::text, CASE WHEN room = '100' THEN '999' END, sender, \
                 CASE WHEN sender = 'owner' THEN $2::bigint END, \
                 'private', now() - interval '1 minute', \
                 CASE WHEN room = '600' THEN now() ELSE now() + interval '1 day' END, \
                 room = '700', room = '800', CASE WHEN room = '500' THEN d.id END \
             FROM (VALUES (1, '100', 'owner'), (2, '200', '7'), (3, '300', 'owner'), \
                          (4, '100', '7'), (5, '400', '8'), (6, '500', 'owner'), \
                          (7, '600', 'owner'), (8, '700', '7'), (9, '800', '7'), \
                          (10, '900', '7'), (11, '901', 'owner')) AS h(n, room, sender) \
             CROSS JOIN croffle.channel_conversations d ORDER BY h.n",
        )
        .bind(&c.id)
        .bind(c.config.owner)
        .execute(pool)
        .await
        .expect("stored activity");
        c.config.blocked_rooms.push("901".into());
        c.config.blocked_users.push("8".into());
        let mut rules = c.config.rules.clone();
        rules.retention = 30;
        c.config.overrides.insert("900".into(), rules);
        let mut rules = c.config.rules.clone();
        rules.read_webhooks = true;
        c.config.overrides.insert("800".into(), rules);
        let history = rooms(pool, &c, false).await.expect("history");
        assert_eq!(history, ["300", "100"]);
        let recent = rooms(pool, &c, true).await.expect("recent");
        assert_eq!(recent, ["800", "100", "300", "200"]);
        c.config.all_rooms = false;
        c.config.rooms = vec!["700".into(), "200".into()];
        c.config.rules.read_bots = true;
        let allowed = rooms(pool, &c, true).await.expect("allowed");
        assert_eq!(allowed, ["700", "200"]);
        db.drop().await;
    }

    #[tokio::test]
    async fn only_distinct_eligible_channels_count_toward_the_limit() {
        let db = Database::create().await;
        let c = connection(&db, "slack").await;
        sqlx::query(
            "INSERT INTO croffle.channel_history \
                (connection_id, room, message_id, thread, author, text, expires_at) \
             SELECT $1, CASE WHEN n = 101 THEN 'D0DIRECT1' WHEN n = 102 THEN 'G0GROUP01' \
                 ELSE 'C' || lpad(least(n, 25)::text, 8, '0') END, n::text, \
                 CASE WHEN n BETWEEN 60 AND 100 THEN (n / 10)::text END, \
                 'U0TESTUSER', 'private', now() + interval '1 day' \
             FROM generate_series(1, 102) AS h(n) ORDER BY h.n",
        )
        .bind(&c.id)
        .execute(&db.pool)
        .await
        .expect("many posts in one channel plus two direct messages");
        let expected: Vec<_> = (6..=25).rev().map(|n| format!("C{n:08}")).collect();
        let recent = rooms(&db.pool, &c, true).await.expect("recent");
        assert_eq!(recent, expected);
        let history = rooms(&db.pool, &c, false).await.expect("history");
        assert!(history.is_empty());
        db.drop().await;
    }
}
