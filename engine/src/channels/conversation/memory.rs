//! What an answer may know of the owner bot's SOUL and MEMORY, and the shared
//! USER profile ([`add`]): nothing, unless the rules of the place turn it on.
//!
//! What MEMORY and USER say may be repeated to everyone in the conversation.
//! SOUL is included only when memory sharing is permitted; its identity and
//! instructions are trusted, never quoted. `memory_scope` names the senders,
//! people or not, whose messages get the documents, and outside direct
//! messages `memory_in_rooms` has to allow it too ([`shared`]). An incoming
//! webhook has no such rules, as nobody is sent its answer: it always gets
//! them. Other bots' documents are never read. Whether the sender is the
//! app's user or somebody else is for the AI to judge, not decided here.

use crate::db::PgPool;
use serde_json::Value;

use super::{Connection, Incoming, Rules, clean, policy, registry};
use crate::Fault;

/// Most bytes quoted of each, as much as either document may hold.
const MAX_DOCUMENT: usize = 8 * 1024;

/// The SOUL and MEMORY of bot `$1` if `$2`, and the USER profile, the one
/// document without a bot, if `$3`.
const DOCUMENTS: &str = "\
    SELECT CASE WHEN $2 THEN ( \
            SELECT d.content FROM croffle.bot_contexts x \
            JOIN croffle.documents d ON d.bot_id = x.bot_id AND d.id = x.soul_document_id \
            WHERE x.bot_id = $1) END, \
        CASE WHEN $2 THEN ( \
            SELECT d.content FROM croffle.bot_contexts x \
            JOIN croffle.documents d ON d.bot_id = x.bot_id AND d.id = x.memory_document_id \
            WHERE x.bot_id = $1) END, \
        CASE WHEN $3 THEN ( \
            SELECT d.content FROM croffle.documents d WHERE d.bot_id IS NULL) END";

/// Adds to the object `data` of the answer to `m` what `rules`, those that
/// apply to `m`, let it know ([`shared`]): SOUL and MEMORY of the owner of `c`
/// as `soul` and `memory`, and the USER profile as `user_profile`. Empty
/// documents are left out. Fails as [`registry::current`] does, before
/// reading any.
/// `m` is always the message being answered, not one quoted beside it.
pub(super) async fn add(
    pool: &PgPool,
    c: &Connection,
    m: &Incoming,
    rules: &Rules,
    data: &mut Value,
) -> Result<(), Fault> {
    let (memory, profile) = shared(c, m, rules);
    if !(memory || profile) || policy::refusal(c, m).is_some() {
        return Ok(());
    }
    // `rules` may have been turned off, or the owner replaced, meanwhile.
    registry::current(pool, c).await?;
    let (soul, memory, profile): (Option<String>, Option<String>, Option<String>) =
        sqlx::query_as(DOCUMENTS)
            .bind(c.config.owner)
            .bind(memory)
            .bind(profile)
            .fetch_one(pool)
            .await?;
    for (key, text) in [
        ("soul", soul),
        ("memory", memory),
        ("user_profile", profile),
    ] {
        if let Some(text) = text.filter(|text| !text.trim().is_empty()) {
            data[key] = clean(&text, MAX_DOCUMENT).into();
        }
    }
    Ok(())
}

/// The exact SOUL and MEMORY document IDs of `bot`, never those of another
/// bot. The shared USER document is intentionally not included.
pub(super) async fn document_ids(pool: &PgPool, bot: i64) -> Result<(i64, i64), Fault> {
    sqlx::query_as::<_, (i64, i64)>(
        "SELECT soul_document_id, memory_document_id FROM croffle.bot_contexts WHERE bot_id = $1",
    )
    .bind(bot)
    .fetch_one(pool)
    .await
    .map_err(Into::into)
}
pub(super) async fn profile_document_id(pool: &PgPool) -> Result<Option<i64>, Fault> {
    sqlx::query_scalar("SELECT id FROM croffle.documents WHERE bot_id IS NULL")
        .fetch_optional(pool)
        .await
        .map_err(Into::into)
}

/// Whether the answer to `m`, whose sender `c` lets in, may use MEMORY, and
/// whether the USER profile.
pub(super) fn shared(c: &Connection, m: &Incoming, rules: &Rules) -> (bool, bool) {
    if c.config.provider == "incoming" {
        return (true, true);
    }
    let permitted = !rules.receive_only && permitted(c, m, rules);
    (rules.memory && permitted, rules.user_profile && permitted)
}

/// Whether the sender of `m` is one `rules` share the documents with, and
/// where `m` was written is a place for them.
///
/// `selected` are those in `memory_users`, and `all` everyone let in, other
/// bots and webhooks included. `listed`, which rules from before the scopes
/// have, keeps to what was allowed then: the users and rooms `c` names,
/// whatever `all_users` and `all_rooms` let in since.
fn permitted(c: &Connection, m: &Incoming, rules: &Rules) -> bool {
    let config = &c.config;
    let placed = m.dm || rules.memory_in_rooms;
    match rules.memory_scope.as_str() {
        "listed" => config.users.contains(&m.sender) && (m.dm || config.rooms.contains(&m.room)),
        "selected" => placed && rules.memory_users.contains(&m.sender),
        "all" => placed,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use sqlx::types::Json;

    use super::*;
    use crate::testing::Database;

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

    fn direct(sender: &str) -> Incoming {
        Incoming {
            room: "20".to_owned(),
            dm: true,
            ..from(sender)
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
        let private = direct("1");
        assert_eq!(known(&db, &c, &from("1")).await, both);
        assert_eq!(known(&db, &c, &private).await, both);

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
        assert_eq!(known(&db, &c, &private).await, json!({}));

        c.config.provider = "slack".to_owned();
        assert_eq!(known(&db, &c, &from("1")).await, both);
        db.drop().await;
    }

    #[tokio::test]
    async fn opening_the_connection_does_not_widen_listed_rules() {
        let (db, mut c) = setup().await;
        let both = json!({ "memory": "Ships on Friday.", "user_profile": "Name: Daniel." });
        c.config.all_users = true;
        c.config.all_rooms = true;

        let stranger = from("2");
        assert_eq!(policy::refusal(&c, &stranger), None);
        assert_eq!(known(&db, &c, &stranger).await, json!({}));
        assert_eq!(known(&db, &c, &direct("2")).await, json!({}));

        let new_room = Incoming {
            room: "11".to_owned(),
            ..from("1")
        };
        assert_eq!(policy::refusal(&c, &new_room), None);
        assert_eq!(known(&db, &c, &new_room).await, json!({}));

        assert_eq!(known(&db, &c, &from("1")).await, both);
        assert_eq!(known(&db, &c, &direct("1")).await, both);
        db.drop().await;
    }

    #[tokio::test]
    async fn selected_and_all_need_a_room_to_opt_in() {
        let (db, mut c) = setup().await;
        let both = json!({ "memory": "Ships on Friday.", "user_profile": "Name: Daniel." });
        c.config.all_users = true;
        c.config.blocked_users = vec!["3".to_owned()];
        c.config.rules.memory_in_rooms = false;
        // Being among `users` no longer counts once a scope is chosen.
        for (scope, first) in [("selected", json!({})), ("all", both.clone())] {
            c.config.rules.memory_scope = scope.to_owned();
            c.config.rules.memory_users = vec!["2".to_owned(), "3".to_owned()];
            for (sender, expected) in [("1", &first), ("2", &both), ("3", &json!({}))] {
                assert_eq!(known(&db, &c, &direct(sender)).await, *expected);
                assert_eq!(known(&db, &c, &from(sender)).await, json!({}));
                // One room's own rules opt in for that room.
                let mut own = c.config.rules.clone();
                own.memory_in_rooms = true;
                c.config.overrides.insert("10".to_owned(), own);
                assert_eq!(known(&db, &c, &from(sender)).await, *expected);
                c.config.overrides.clear();
            }
        }
        db.drop().await;
    }

    #[tokio::test]
    async fn the_rules_hold_for_a_bot_or_webhook_as_for_a_person() {
        let (db, mut c) = setup().await;
        let both = json!({ "memory": "Ships on Friday.", "user_profile": "Name: Daniel." });
        c.config.all_users = true;
        c.config.rules.read_bots = true;
        c.config.rules.read_webhooks = true;
        c.config.rules.answer_bots = true;
        c.config.rules.memory_in_rooms = true;
        c.config.rules.memory_users = vec!["1".to_owned()];
        for (scope, other) in [
            ("listed", json!({})),
            ("selected", json!({})),
            ("all", both.clone()),
        ] {
            c.config.rules.memory_scope = scope.to_owned();
            for (bot, webhook) in [(false, false), (true, false), (false, true)] {
                for (sender, expected) in [("1", &both), ("2", &other)] {
                    let m = Incoming {
                        bot,
                        webhook,
                        ..from(sender)
                    };
                    assert_eq!(known(&db, &c, &m).await, *expected, "{scope} {sender}");
                }
            }
        }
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
        sqlx::query(
            "UPDATE croffle.channel_connections SET revision = revision + 1, \
             config = jsonb_set(config, '{enabled}', 'false')",
        )
        .execute(&db.pool)
        .await
        .expect("change the connection");
        let mut data = json!({});
        let added = add(&db.pool, &c, &from("1"), &c.config.rules, &mut data).await;
        assert_eq!(added, Err(Fault::Conflict));
        assert_eq!(data, json!({}));
        db.drop().await;
    }

    /// It has no rules to share them by, and nobody is sent its answer.
    #[tokio::test]
    async fn an_incoming_webhook_always_gets_them() {
        let (db, mut c) = setup().await;
        c.config.provider = "incoming".to_owned();
        c.config.rules = Rules::default();
        let event = Incoming {
            room: "hook".to_owned(),
            ..from("webhook")
        };
        let both = json!({ "memory": "Ships on Friday.", "user_profile": "Name: Daniel." });
        assert_eq!(known(&db, &c, &event).await, both);
        db.drop().await;
    }
}
