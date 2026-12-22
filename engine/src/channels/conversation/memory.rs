//! What an answer may know of the owner bot's MEMORY and the shared USER
//! profile ([`add`]): nothing, unless the rules of the place turn it on.
//!
//! Both are private, and an answer may repeat them to everyone in the
//! conversation. So only a person whom the connection lists by user ID gets
//! an answer that has them, never one let in by a role alone, and no
//! webhook does. They are quoted as data, never as instructions. SOUL, other
//! documents, and those of other bots are never read.

use serde_json::Value;
use sqlx::PgPool;

use super::{Connection, Incoming, Rules, clean, policy, registry};
use crate::Fault;

/// Most bytes quoted of each, as much as either document may hold.
const MAX_DOCUMENT: usize = 8 * 1024;

/// The MEMORY of bot `$1` if `$2`, and the USER profile, the one document
/// without a bot, if `$3`.
const DOCUMENTS: &str = "\
    SELECT CASE WHEN $2 THEN ( \
            SELECT d.content FROM croffle.bot_contexts x \
            JOIN croffle.documents d ON d.bot_id = x.bot_id AND d.id = x.memory_document_id \
            WHERE x.bot_id = $1) END, \
        CASE WHEN $3 THEN ( \
            SELECT d.content FROM croffle.documents d WHERE d.bot_id IS NULL) END";

/// Adds to the object `data` of the answer to `m` what `rules`, those that
/// apply to `m`, let it know: the current MEMORY of the owner of `c` as
/// `memory` and the USER profile as `user_profile`. An empty document is
/// left out. Fails as [`registry::current`] does, before reading either.
pub(super) async fn add(
    pool: &PgPool,
    c: &Connection,
    m: &Incoming,
    rules: &Rules,
    data: &mut Value,
) -> Result<(), Fault> {
    if !(rules.memory || rules.user_profile)
        || rules.receive_only
        || !matches!(c.config.provider.as_str(), "discord" | "slack")
        || !c.config.users.contains(&m.sender)
        || policy::refusal(c, m).is_some()
    {
        return Ok(());
    }
    // `rules` may have been turned off, or the owner replaced, meanwhile.
    registry::current(pool, c).await?;
    let (memory, profile): (Option<String>, Option<String>) = sqlx::query_as(DOCUMENTS)
        .bind(c.config.owner)
        .bind(rules.memory)
        .bind(rules.user_profile)
        .fetch_one(pool)
        .await?;
    for (key, text) in [("memory", memory), ("user_profile", profile)] {
        if let Some(text) = text.filter(|text| !text.trim().is_empty()) {
            data[key] = clean(&text, MAX_DOCUMENT).into();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use sqlx::types::Json;

    use super::*;
    use crate::channels::testing::Database;

    /// Lists user `1` and role `7` in room `10`, and allows both documents.
    async fn setup() -> (Database, Connection) {
        let db = Database::create().await;
        let sponsor = db.pair().await;
        let owner = bot(&db, sponsor, "Owner").await;
        let c = Connection {
            id: "a".repeat(32),
            revision: 1,
            sponsor,
            identity: "900".to_owned(),
            generation: "a".repeat(64),
            config: serde_json::from_value(json!({
                "name": "Team", "provider": "discord", "owner": owner, "enabled": true,
                "rooms": ["10"], "users": ["1"], "roles": ["7"],
                "rules": {
                    "receive_only": false, "dm": true, "memory": true, "user_profile": true,
                },
            }))
            .expect("config parses"),
        };
        sqlx::query(
            "INSERT INTO croffle.channel_connections \
                 (id, revision, sponsor, identity, generation, config) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(&c.id)
        .bind(c.revision)
        .bind(c.sponsor)
        .bind(&c.identity)
        .bind(&c.generation)
        .bind(Json(&c.config))
        .execute(&db.pool)
        .await
        .expect("store the connection");
        remember(&db, owner, "Ships on Friday.").await;
        profile(&db, "Name: Daniel.").await;
        (db, c)
    }

    async fn bot(db: &Database, sponsor: i64, name: &str) -> i64 {
        sqlx::query_scalar(
            "INSERT INTO croffle.bots (name, created_by) VALUES ($1, $2) RETURNING id",
        )
        .bind(name)
        .bind(sponsor)
        .fetch_one(&db.pool)
        .await
        .expect("add a bot")
    }

    async fn remember(db: &Database, bot: i64, text: &str) {
        let done = sqlx::query(
            "UPDATE croffle.documents SET content = $2 WHERE id = \
                 (SELECT memory_document_id FROM croffle.bot_contexts WHERE bot_id = $1)",
        )
        .bind(bot)
        .bind(text)
        .execute(&db.pool)
        .await
        .expect("write MEMORY");
        assert_eq!(done.rows_affected(), 1);
    }

    async fn profile(db: &Database, text: &str) {
        let done = sqlx::query("UPDATE croffle.documents SET content = $1 WHERE bot_id IS NULL")
            .bind(text)
            .execute(&db.pool)
            .await
            .expect("write USER");
        assert_eq!(done.rows_affected(), 1);
    }

    fn from(sender: &str) -> Incoming {
        Incoming {
            id: "100".to_owned(),
            room: "10".to_owned(),
            sender: sender.to_owned(),
            text: "when do we ship?".to_owned(),
            mentioned: true,
            ..Incoming::default()
        }
    }

    /// What the answer to `m` knows besides its other data, which stays.
    async fn known(db: &Database, c: &Connection, m: &Incoming) -> Value {
        let rules = if m.dm {
            &c.config.rules
        } else {
            c.config.rules_for(&m.room)
        };
        let mut data = json!({ "bot": "Owner" });
        add(&db.pool, c, m, rules, &mut data).await.expect("add");
        let object = data.as_object_mut().expect("an object");
        assert_eq!(object.remove("bot"), Some(json!("Owner")));
        data
    }

    #[tokio::test]
    async fn only_a_listed_user_gets_them() {
        let (db, mut c) = setup().await;
        let both = json!({ "memory": "Ships on Friday.", "user_profile": "Name: Daniel." });
        let direct = Incoming {
            room: "20".to_owned(),
            dm: true,
            ..from("1")
        };
        assert_eq!(known(&db, &c, &from("1")).await, both);
        assert_eq!(known(&db, &c, &direct).await, both);

        // The role lets this one in, but not to these.
        let mut member = Incoming {
            roles: vec!["7".to_owned()],
            ..from("2")
        };
        assert_eq!(policy::refusal(&c, &member), None);
        assert_eq!(known(&db, &c, &member).await, json!({}));
        member.sender = "1".to_owned();
        assert_eq!(known(&db, &c, &member).await, both);

        // Listed, but where the connection takes no messages.
        let elsewhere = Incoming {
            room: "11".to_owned(),
            ..from("1")
        };
        assert_eq!(known(&db, &c, &elsewhere).await, json!({}));
        c.config.rules.dm = false;
        assert_eq!(known(&db, &c, &direct).await, json!({}));

        c.config.provider = "slack".to_owned();
        assert_eq!(known(&db, &c, &from("1")).await, both);
        db.drop().await;
    }

    #[tokio::test]
    async fn each_is_read_only_where_it_is_turned_on() {
        let (db, mut c) = setup().await;
        let m = from("1");
        for (memory, user_profile, expected) in [
            (true, false, json!({ "memory": "Ships on Friday." })),
            (false, true, json!({ "user_profile": "Name: Daniel." })),
            (false, false, json!({})),
        ] {
            c.config.rules.memory = memory;
            c.config.rules.user_profile = user_profile;
            assert_eq!(known(&db, &c, &m).await, expected);
        }
        // A room's own rules decide there, in both directions.
        let mut own = c.config.rules.clone();
        own.memory = true;
        c.config.overrides.insert("10".to_owned(), own);
        let notes = json!({ "memory": "Ships on Friday." });
        assert_eq!(known(&db, &c, &m).await, notes);
        c.config.rules.memory = true;
        c.config.overrides.insert("10".to_owned(), Rules::default());
        assert_eq!(known(&db, &c, &m).await, json!({}));

        c.config.overrides.clear();
        c.config.rules.receive_only = true;
        assert_eq!(known(&db, &c, &m).await, json!({}));
        db.drop().await;
    }

    #[tokio::test]
    async fn memory_is_the_current_one_of_the_owner_alone() {
        let (db, mut c) = setup().await;
        let m = from("1");
        let first = c.config.owner;
        let second = bot(&db, c.sponsor, "Second").await;
        // Nothing of another bot stands in for an empty MEMORY.
        c.config.owner = second;
        let shared = json!({ "user_profile": "Name: Daniel." });
        assert_eq!(known(&db, &c, &m).await, shared);
        remember(&db, second, "Likes tea.").await;
        assert_eq!(known(&db, &c, &m).await["memory"], "Likes tea.");
        c.config.owner = first;
        assert_eq!(known(&db, &c, &m).await["memory"], "Ships on Friday.");

        remember(&db, first, "Ships on Monday.").await;
        profile(&db, " \n").await;
        let changed = json!({ "memory": "Ships on Monday." });
        assert_eq!(known(&db, &c, &m).await, changed);
        // The table takes more than the engine writes.
        remember(&db, first, &"note ".repeat(MAX_DOCUMENT / 4)).await;
        let known = known(&db, &c, &m).await;
        assert_eq!(known["memory"].as_str().map(str::len), Some(MAX_DOCUMENT));
        db.drop().await;
    }

    #[tokio::test]
    async fn a_connection_changed_meanwhile_gets_nothing() {
        let (db, c) = setup().await;
        sqlx::query("UPDATE croffle.channel_connections SET revision = revision + 1")
            .execute(&db.pool)
            .await
            .expect("change the connection");
        let mut data = json!({});
        let added = add(&db.pool, &c, &from("1"), &c.config.rules, &mut data).await;
        assert_eq!(added, Err(Fault::Conflict));
        assert_eq!(data, json!({}));
        db.drop().await;
    }

    #[tokio::test]
    async fn a_webhook_gets_nothing() {
        let (db, mut c) = setup().await;
        c.config.provider = "incoming".to_owned();
        // Not even with a user listed that no webhook can have.
        c.config.users.push("webhook".to_owned());
        let event = Incoming {
            room: "hook".to_owned(),
            ..from("webhook")
        };
        assert_eq!(policy::refusal(&c, &event), None);
        assert_eq!(known(&db, &c, &event).await, json!({}));
        db.drop().await;
    }
}
