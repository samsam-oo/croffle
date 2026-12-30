//! Upgrades of existing chats. Migration `0048` ends groups: chats that
//! shared one become independent chats with the same bots, nothing else
//! lost. Migration `0050` marks the chats that hold nothing but a channel
//! conversation, and only those. Migration `0122` archives imported chats.
//! Migrations `0162`, `0167` and `0168` came after later numbers were in use.

use croffle_engine::db;
use croffle_engine::db::PgPool;

use crate::support::TestDb;

/// The last migration in which a chat belongs to a group.
const WITH_GROUPS: i64 = 47;
const WITHOUT_GROUPS: i64 = 48;
/// The last migration in which every chat is listed.
const ALL_LISTED: i64 = 49;
const CHANNEL_ONLY: i64 = 50;

/// Every chat but its title and former group, as JSON text by ID.
const CHATS: &str = "\
    SELECT id, (to_jsonb(s) - 'title' - 'group_id' - 'group_title')::text \
    FROM croffle.sessions s ORDER BY id";
const TITLES: &str = "SELECT id, title FROM croffle.sessions ORDER BY id";
const HISTORY: &str = "SELECT session_id, text FROM croffle.events ORDER BY cursor";
/// Every chat but its new mark, as JSON text by ID.
const UNMARKED: &str = "\
    SELECT id, (to_jsonb(s) - 'channel_only')::text FROM croffle.sessions s ORDER BY id";
const ORDER: &str = "SELECT chat_id, position::text FROM croffle.chat_order ORDER BY position";

async fn rows(pool: &PgPool, query: &'static str) -> Vec<(i64, String)> {
    sqlx::query_as(query)
        .fetch_all(pool)
        .await
        .expect("read rows")
}

async fn legacy_device(pool: &PgPool) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO croffle.devices (kind, key_hash) VALUES ('device', $1) RETURNING id",
    )
    .bind(vec![9_u8; 32])
    .fetch_one(pool)
    .await
    .expect("insert a device")
}

async fn legacy_bot(pool: &PgPool, device: i64, name: &str) -> i64 {
    sqlx::query_scalar("INSERT INTO croffle.bots (name, created_by) VALUES ($1, $2) RETURNING id")
        .bind(name)
        .bind(device)
        .fetch_one(pool)
        .await
        .expect("insert a bot")
}

/// A chat of `members`, led by the first: another one of group `group`, or
/// without it the first of a new group named `name`.
async fn legacy_chat(
    pool: &PgPool,
    members: &[i64],
    title: &str,
    group: Option<i64>,
    name: Option<&str>,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO croffle.sessions \
         (bot_id, is_primary, members, title, group_id, group_title, auto_title) \
         VALUES ($1, false, $2, $3, $4, $5, $3 = 'New chat') RETURNING id",
    )
    .bind(members[0])
    .bind(members)
    .bind(title)
    .bind(group)
    .bind(name)
    .fetch_one(pool)
    .await
    .expect("insert a chat")
}

/// The SQLSTATE that refuses a chat of `members` led by `lead`.
async fn refused_chat(pool: &PgPool, lead: i64, members: &[i64]) -> Option<String> {
    let result = sqlx::query(
        "INSERT INTO croffle.sessions (bot_id, is_primary, members) VALUES ($1, false, $2)",
    )
    .bind(lead)
    .bind(members)
    .execute(pool)
    .await;
    sqlstate(&result.expect_err("the chat is refused"))
}

fn sqlstate(error: &sqlx::Error) -> Option<String> {
    Some(error.as_database_error()?.code()?.into_owned())
}

/// Two chats of one group keep their bots, state, and own histories but
/// share nothing afterwards: even the group's first chat can change or go
/// without the other. Only "General" takes the name of its group.
#[tokio::test(flavor = "multi_thread")]
async fn chats_of_one_group_become_independent_with_the_same_bots() {
    let db = TestDb::create().await;
    let pool = db.pool().await;
    db::migrator()
        .run_to(WITH_GROUPS, pool.raw())
        .await
        .expect("migrate to before the end of groups");
    let device = legacy_device(&pool).await;
    let lead = legacy_bot(&pool, device, "Croffle").await;
    let bea = legacy_bot(&pool, device, "Bea").await;
    let members = [lead, bea];
    let primary: i64 =
        sqlx::query_scalar("INSERT INTO croffle.sessions (bot_id) VALUES ($1) RETURNING id")
            .bind(lead)
            .fetch_one(&pool)
            .await
            .expect("insert a primary chat");
    let first = legacy_chat(&pool, &members, "Kickoff", None, Some("Crew")).await;
    let sibling = legacy_chat(&pool, &members, "General", Some(first), None).await;
    let untitled = legacy_chat(&pool, &members, "New chat", Some(first), None).await;
    // A group never named beyond the placeholder has no name to hand on.
    let unnamed = legacy_chat(&pool, &members, "General", None, Some("New chat")).await;
    sqlx::query(
        "WITH folder AS ( \
             INSERT INTO croffle.chat_folders (title) VALUES ('Plans') RETURNING id \
         ) UPDATE croffle.sessions SET folder_id = folder.id, pinned = true, \
             archived = true, placed_by_hand = true FROM folder WHERE sessions.id = $1",
    )
    .bind(sibling)
    .execute(&pool)
    .await
    .expect("file, pin, and archive the sibling");
    for (position, (chat, text)) in [(sibling, "sibling room"), (first, "first room")]
        .into_iter()
        .enumerate()
    {
        sqlx::query(
            "INSERT INTO croffle.events (actor_id, kind, bot_id, session_id, approval_id, text) \
             VALUES ($1, 'user', 0, $2, 0, $3)",
        )
        .bind(device)
        .bind(chat)
        .bind(text)
        .execute(&pool)
        .await
        .expect("insert a message");
        sqlx::query("INSERT INTO croffle.chat_order (position, chat_id) VALUES ($1, $2)")
            .bind(i32::try_from(position).expect("a small position"))
            .bind(chat)
            .execute(&pool)
            .await
            .expect("place a chat");
    }
    let chats = rows(&pool, CHATS).await;
    let history = rows(&pool, HISTORY).await;
    let order = rows(&pool, ORDER).await;

    db::migrator()
        .run_to(WITHOUT_GROUPS, pool.raw())
        .await
        .expect("end the groups");

    assert_eq!(rows(&pool, CHATS).await, chats);
    assert_eq!(rows(&pool, HISTORY).await, history);
    assert_eq!(rows(&pool, ORDER).await, order);
    let titles = [
        (primary, "General"),
        (first, "Kickoff"),
        (sibling, "Crew"),
        (untitled, "New chat"),
        (unnamed, "General"),
    ]
    .map(|(id, title)| (id, title.to_owned()));
    assert_eq!(rows(&pool, TITLES).await, titles);

    // A chat still keeps its own 2 or more distinct bots, the lead included.
    let changed = sqlx::query("UPDATE croffle.sessions SET members = $2 WHERE id = $1")
        .bind(sibling)
        .bind([bea, lead])
        .execute(&pool)
        .await;
    let changed = changed.expect_err("the bots of a chat are fixed");
    assert_eq!(sqlstate(&changed).as_deref(), Some("55000"));
    let cat = legacy_bot(&pool, device, "Cat").await;
    for (leader, bots) in [
        (lead, vec![lead]),
        (lead, vec![lead, lead]),
        (cat, vec![lead, bea]),
    ] {
        let code = refused_chat(&pool, leader, &bots).await;
        assert_eq!(code.as_deref(), Some("23514"), "{leader} in {bots:?}");
    }

    // The chat the group was made of goes; its siblings do not notice.
    sqlx::query("UPDATE croffle.sessions SET title = 'Renamed' WHERE id = $1")
        .bind(first)
        .execute(&pool)
        .await
        .expect("rename the first chat");
    assert_eq!(rows(&pool, TITLES).await[2], titles[2]);
    sqlx::query("DELETE FROM croffle.sessions WHERE id = $1")
        .bind(first)
        .execute(&pool)
        .await
        .expect("nothing refers to the first chat");
    let mut left = chats;
    left.retain(|(id, _)| *id != first);
    assert_eq!(rows(&pool, CHATS).await, left);

    pool.close().await;
    db.drop_database().await;
}

/// Only a chat made for a channel connection and never used otherwise is
/// marked, whether its connection still exists or not and whatever its
/// place in the list. A primary chat, a chat somebody also wrote in, and an
/// empty one stay as they are, and no row, message, or place is lost.
#[tokio::test(flavor = "multi_thread")]
async fn chats_holding_only_channel_messages_are_marked_and_nothing_is_lost() {
    let db = TestDb::create().await;
    let pool = db.pool().await;
    db::migrator()
        .run_to(ALL_LISTED, pool.raw())
        .await
        .expect("migrate to before the mark");
    let device = legacy_device(&pool).await;
    let bot = legacy_bot(&pool, device, "Croffle").await;
    let bea = legacy_bot(&pool, device, "Bea").await;
    let chat = async |primary: bool, members: &[i64], title: &str| -> i64 {
        sqlx::query_scalar(
            "INSERT INTO croffle.sessions (bot_id, is_primary, members, title) \
             VALUES ($1, $2, $3, $4) RETURNING id",
        )
        .bind(bot)
        .bind(primary)
        .bind(members)
        .bind(title)
        .fetch_one(&pool)
        .await
        .expect("insert a chat")
    };
    let say = async |chat: i64, kind: &str| {
        sqlx::query(
            "INSERT INTO croffle.events (actor_id, kind, bot_id, session_id, approval_id, text) \
             VALUES ($1, $2, $3, $4, 0, $5)",
        )
        .bind(device)
        .bind(kind)
        .bind(bot)
        .bind(chat)
        .bind(format!("{kind} in {chat}"))
        .execute(&pool)
        .await
        .expect("insert an event");
    };
    let primary = chat(true, &[], "General").await;
    let connected = chat(false, &[], "Slack thread 1").await;
    let removed = chat(false, &[], "Discord thread 1").await;
    let mixed = chat(false, &[], "Slack thread 2").await;
    let started = chat(false, &[], "Slack thread 3").await;
    let regular = chat(false, &[], "Notes").await;
    let empty = chat(false, &[], "Empty").await;
    let group = chat(false, &[bot, bea], "Crew").await;
    say(primary, "session").await;
    for id in [primary, connected, removed, mixed, started, removed] {
        say(id, "channel").await;
    }
    for (id, kind) in [
        (mixed, "user"),
        (mixed, "assistant"),
        // A turn that never got as far as an answer is history as well.
        (started, "ai_started"),
        (regular, "user"),
        (group, "user"),
        (mixed, "channel"),
    ] {
        say(id, kind).await;
    }
    sqlx::query(
        "WITH connection AS ( \
             INSERT INTO croffle.channel_connections (id, sponsor, identity, generation, config) \
             VALUES (repeat('a', 32), $1, '', repeat('b', 64), '{\"provider\": \"incoming\"}') \
             RETURNING id \
         ) INSERT INTO croffle.channel_conversations (connection_id, bot_id, key, session_id) \
         SELECT id, $2, 'thread', $3 FROM connection",
    )
    .bind(device)
    .bind(bot)
    .bind(connected)
    .execute(&pool)
    .await
    .expect("tie a chat to a connection");
    sqlx::query(
        "WITH folder AS ( \
             INSERT INTO croffle.chat_folders (title) VALUES ('Work') RETURNING id \
         ) UPDATE croffle.sessions SET folder_id = folder.id, pinned = true, \
             archived = true, placed_by_hand = true FROM folder WHERE sessions.id = $1",
    )
    .bind(removed)
    .execute(&pool)
    .await
    .expect("file, pin, and archive a channel chat");
    sqlx::query("INSERT INTO croffle.chat_order (position, chat_id) VALUES (0, $1), (1, $2)")
        .bind(removed)
        .bind(regular)
        .execute(&pool)
        .await
        .expect("place two chats");
    let chats = rows(&pool, UNMARKED).await;
    let history = rows(&pool, HISTORY).await;
    let order = rows(&pool, ORDER).await;

    db::migrator()
        .run_to(CHANNEL_ONLY, pool.raw())
        .await
        .expect("mark the channel chats");

    let marked: Vec<i64> =
        sqlx::query_scalar("SELECT id FROM croffle.sessions WHERE channel_only ORDER BY id")
            .fetch_all(&pool)
            .await
            .expect("read the marked chats");
    assert_eq!(
        marked,
        [connected, removed],
        "not {primary}, {mixed}, {started}, {regular}, {empty}, or {group}"
    );
    assert_eq!(rows(&pool, UNMARKED).await, chats);
    assert_eq!(rows(&pool, HISTORY).await, history);
    assert_eq!(rows(&pool, ORDER).await, order);

    pool.close().await;
    db.drop_database().await;
}

#[tokio::test]
async fn upgrade_archives_imported_direct_chats_once_even_if_continued() {
    const DETAILS: &str = "\
        SELECT id, (to_jsonb(s) - 'archived')::text FROM croffle.sessions s ORDER BY id";
    let db = TestDb::create().await;
    let pool = db.pool().await;
    db::migrator()
        .run_to(121, pool.raw())
        .await
        .expect("before imported chats were archived");
    let device = legacy_device(&pool).await;
    let bot = legacy_bot(&pool, device, "Croffle").await;
    let other = legacy_bot(&pool, device, "Bea").await;
    sqlx::query(
        "INSERT INTO croffle.sessions (bot_id, title, is_primary, members) VALUES \
            ($1, 'General', true, '{}'), ($1, 'Crew', false, ARRAY[$1, $2]), \
            ($1, 'Continued', false, '{}'), ($1, 'Untouched', false, '{}'), \
            ($1, 'Ordinary', false, '{}'), ($1, 'Split', false, '{}')",
    )
    .bind(bot)
    .bind(other)
    .execute(&pool)
    .await
    .expect("create existing chats");
    sqlx::query(
        "WITH folder AS ( \
             INSERT INTO croffle.chat_folders (title) VALUES ('Plans') RETURNING id \
         ) UPDATE croffle.sessions SET folder_id = folder.id, pinned = true, \
             placed_by_hand = true FROM folder WHERE sessions.title = 'Continued'",
    )
    .execute(&pool)
    .await
    .expect("file and pin the continued import");
    for (title, kind) in [
        ("Continued", "import_user"),
        ("Continued", "user"),
        ("Continued", "assistant"),
        ("Untouched", "import_assistant"),
        ("Split", "import_user_part"),
        ("Split", "import_user"),
        ("Ordinary", "user"),
        // Even an import marker must not archive a primary or group chat.
        ("General", "import_user"),
        ("Crew", "import_assistant"),
    ] {
        sqlx::query(
            "INSERT INTO croffle.events (actor_id, kind, bot_id, session_id, approval_id, text) \
             SELECT $1, $2, bot_id, id, 0, 'import_user' FROM croffle.sessions WHERE title = $3",
        )
        .bind(device)
        .bind(kind)
        .bind(title)
        .execute(&pool)
        .await
        .expect("insert a message");
    }
    let details = rows(&pool, DETAILS).await;
    let history = rows(&pool, HISTORY).await;
    let archived = async || -> Vec<String> {
        sqlx::query_scalar("SELECT title FROM croffle.sessions WHERE archived ORDER BY title")
            .fetch_all(&pool)
            .await
            .expect("read archived chats")
    };

    db::migrator()
        .run_to(122, pool.raw())
        .await
        .expect("archive existing imports");
    assert_eq!(archived().await, ["Continued", "Split", "Untouched"]);
    assert_eq!(rows(&pool, DETAILS).await, details);
    assert_eq!(rows(&pool, HISTORY).await, history);

    sqlx::query("UPDATE croffle.sessions SET archived = false WHERE title = 'Continued'")
        .execute(&pool)
        .await
        .expect("restore a chat");
    db::migrate(&pool).await.expect("next startup");
    assert_eq!(archived().await, ["Split", "Untouched"]);

    pool.close().await;
    db.drop_database().await;
}

/// Hidden chats, the marks of events and forks end in the same tables and
/// views, also where `0163`, `0166` and `0169` were applied before them, and
/// what was there stays.
#[tokio::test(flavor = "multi_thread")]
async fn late_migrations_end_in_the_same_schema() {
    /// The columns of what they change, by place.
    const COLUMNS: &str = "\
        SELECT ordinal_position::bigint, string_agg(table_name || '.' || column_name \
            || ' ' || data_type || ' ' || coalesce(column_default, ''), ', ' ORDER BY table_name) \
        FROM information_schema.columns WHERE table_schema = 'croffle' \
            AND table_name IN ('sessions', 'events', 'event_records') \
        GROUP BY ordinal_position ORDER BY ordinal_position";
    const LATE: [i64; 3] = [162, 167, 168];

    let fresh = TestDb::migrated().await;
    let fresh_pool = fresh.pool().await;
    let db = TestDb::create().await;
    let pool = db.pool().await;
    // Reproduce the historical schema before the missing migrations landed.
    // Later migrations (including RLS) require those tables to be complete.
    let mut early = db::migrator();
    early.migrations = early
        .iter()
        .filter(|migration| migration.version <= 170 && !LATE.contains(&migration.version))
        .cloned()
        .collect::<Vec<_>>()
        .into();
    early.run(pool.raw()).await.expect("migrate without them");
    let device = legacy_device(&pool).await;
    let bot = legacy_bot(&pool, device, "Croffle").await;
    let chat: i64 =
        sqlx::query_scalar("INSERT INTO croffle.sessions (bot_id) VALUES ($1) RETURNING id")
            .bind(bot)
            .fetch_one(&pool)
            .await
            .expect("insert a chat");
    sqlx::query(
        "INSERT INTO croffle.events (actor_id, kind, bot_id, session_id, approval_id, text) \
         VALUES ($1, 'user', $2, $3, 0, 'hello')",
    )
    .bind(device)
    .bind(bot)
    .bind(chat)
    .execute(&pool)
    .await
    .expect("insert a message");
    let history = rows(&pool, HISTORY).await;

    db::migrate(&pool).await.expect("migrate the rest");
    assert_eq!(rows(&pool, HISTORY).await, history);
    assert_eq!(rows(&pool, COLUMNS).await, rows(&fresh_pool, COLUMNS).await);
    let plain: bool = sqlx::query_scalar(
        "SELECT NOT hidden AND peer_bot IS NULL AND fork_of IS NULL AND rewound = 0 \
         FROM croffle.sessions WHERE id = $1",
    )
    .bind(chat)
    .fetch_one(&pool)
    .await
    .expect("read the chat");
    assert!(plain);
    fresh_pool.close().await;
    fresh.drop_database().await;
    pool.close().await;
    db.drop_database().await;
}
