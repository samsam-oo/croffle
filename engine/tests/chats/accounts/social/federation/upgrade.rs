//! Preserve local contacts and a room at the old invitation protocol's
//! ceiling across the change to a shared principal namespace.

use croffle_engine::db;

use super::*;
use crate::support::{TestDb, TestServer};

#[tokio::test]
async fn upgrading_a_full_local_room_preserves_the_friend_and_accepts_post_257() {
    let db = TestDb::create().await;
    let pool = db.pool().await;
    db::migrator()
        .run_to(103, pool.raw())
        .await
        .expect("pre-federation database");
    let owner: String = sqlx::query_scalar("SELECT id FROM croffle.users WHERE is_primary")
        .fetch_one(&pool)
        .await
        .expect("primary account");
    let peer: String = sqlx::query_scalar(
        "INSERT INTO croffle.users (username, name, provisioned) VALUES ('bob','Bob',true) RETURNING id",
    ).fetch_one(&pool).await.expect("local contact");
    sqlx::query(
        "INSERT INTO croffle.friends (left_id, right_id, requested_by, accepted) \
         VALUES (least($1, $2), greatest($1, $2), $1, true)",
    )
    .bind(&owner)
    .bind(&peer)
    .execute(&pool)
    .await
    .expect("friendship");
    let id = "cd".repeat(16);
    let member =
        |id: &str, name: &str| json!({"id":id, "name":name, "bot":null, "allow_bots":false});
    let timeline = json!({"id":id, "title":"Plans", "host":owner, "status":"active",
                          "members":[member(&owner, "Owner"), member(&peer, "Bob")]});
    sqlx::query(
        "INSERT INTO croffle.local_rooms (id, timeline) \
         SELECT $1, $2::jsonb || jsonb_build_object('messages', jsonb_agg(jsonb_build_object( \
             'id', lpad(to_hex(n),32,'0'), 'kind','message', 'author',$3::text, 'via_bot',false, \
             'target',null, 'reply_to',null, 'text',n::text) ORDER BY n)) \
         FROM generate_series(1,256) n",
    )
    .bind(&id)
    .bind(&timeline)
    .bind(&peer)
    .execute(&pool)
    .await
    .expect("full room");
    sqlx::query(
        "INSERT INTO croffle.local_members (room, user_id, bot_ids) VALUES ($1,$2,'{}'), ($1,$3,'{}')",
    ).bind(&id).bind(&owner).bind(&peer).execute(&pool).await.expect("room seats");
    // The owner already has the current copy, and nothing new is due.
    sqlx::query(
        "WITH copied AS (INSERT INTO croffle.people_rooms (id, me, timeline, local_version, local_policy) \
             SELECT id, $2, timeline, 0, 0 FROM croffle.local_rooms WHERE id = $1 RETURNING id) \
         UPDATE croffle.local_members m SET delivered = 0 FROM copied \
         WHERE m.room = copied.id AND m.user_id = $2",
    )
    .bind(&id)
    .bind(&owner)
    .execute(&pool)
    .await
    .expect("delivered copy");

    db::migrate(&pool).await.expect("upgrade");
    // Bob is only a directory/contact fixture: no legacy workspace database,
    // devices or private data exist to import.
    sqlx::query("UPDATE croffle.users SET workspace_imported = true WHERE id = $1")
        .bind(&peer)
        .execute(&pool)
        .await
        .expect("finish the empty contact fixture's cutover");
    let runtime = db::runtime(&pool).await.expect("runtime role");
    let server = TestServer::start(runtime).await;
    let harness = Harness { db, pool, server };
    let alice = Device::owner(&harness).await;
    assert_eq!(alice.user, owner);
    let social = alice.get(SOCIAL).await;
    let contact = &social["contacts"][0];
    assert_eq!(contact["id"], peer);
    assert_eq!(contact["username"], "bob");
    assert_eq!(contact["relation"], "friend");
    let id = json!(id);
    let upgraded = alice.get(PEOPLE).await;
    assert_eq!(times(&upgraded, &id), [0; 256]);
    assert_eq!(copy(&upgraded, &id)["replies"], true);
    let start = now();
    alice
        .post(PEOPLE, &send(&id, None, "Still here", false))
        .await;
    let snapshot = alice.get(PEOPLE).await;
    let history = room(&snapshot, &id)["messages"]
        .as_array()
        .expect("messages");
    assert_eq!(history.len(), 257);
    assert_eq!(history[0]["text"], "1");
    assert_eq!(history[255]["text"], "256");
    assert_eq!(history[256]["author"], owner);
    assert_eq!(history[256]["text"], "Still here");
    let times = times(&snapshot, &id);
    assert_eq!(times[..256], [0; 256]);
    assert!(start <= times[256] && times[256] <= now());
    harness.finish().await;
}
