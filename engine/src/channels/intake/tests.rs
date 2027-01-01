use super::*;
use crate::testing::Database;
use serde_json::json;

async fn settings(db: &Database, sponsor: i64, platform: &str, room: Option<&str>) {
    let mut value = json!({"sponsor": sponsor, "slack": null, "discord": null, "telegram": null});
    value[platform] = room.into();
    let mut tx = db.pool.begin().await.expect("settings transaction");
    crate::settings::put(&mut tx, sponsor, "channels", &value, false)
        .await
        .expect("save linked room");
    tx.commit().await.expect("commit linked room");
}

#[tokio::test]
async fn reload_pins_linked_room_selection_and_deduplicates_messages() {
    let db = Database::create().await;
    let sponsor = db.pair().await;
    let (bot_id, session_id) = db.chat(sponsor, "Linked bot").await;
    let events = Events::new(db.pool.clone());
    for (platform, before, after) in [
        ("slack", "C0TESTROOM", "C0OTHERROOM"),
        ("discord", "100", "101"),
        ("telegram", "-100", "-200"),
    ] {
        let store = Store {
            pool: db.pool.clone(),
            events: events.clone(),
            platform,
            room: before.into(),
            sponsor,
            bot_id,
            session_id,
        };
        settings(&db, sponsor, platform, Some(before)).await;
        let selected = store.room(before).await.expect("room selection");
        settings(&db, sponsor, platform, Some(after)).await;
        let message = || {
            Some(Incoming {
                id: "1".into(),
                text: "delivered once".into(),
            })
        };
        assert_eq!(
            store
                .accept_in(selected.as_deref(), message(), Some("2"))
                .await,
            Err(Fault::Conflict)
        );
        assert_eq!(store.cursor().await, Ok(None));
        assert_eq!(
            store.room(before).await.expect("current room").as_deref(),
            Some(after)
        );
        store
            .accept_in(Some(after), message(), Some("2"))
            .await
            .expect("new route");
        store
            .accept_in(Some(after), message(), Some("2"))
            .await
            .expect("replayed delivery");
        let stored: Vec<String> = sqlx::query_scalar(
            "SELECT room FROM croffle.channel_messages WHERE platform = $1 ORDER BY message_id",
        )
        .bind(platform)
        .fetch_all(&db.pool)
        .await
        .expect("stored messages");
        assert_eq!(stored, [after]);
        assert_eq!(store.cursor().await, Ok(Some("2".into())));
    }
    let recorded: i64 =
        sqlx::query_scalar("SELECT count(*) FROM croffle.events WHERE kind = 'channel'")
            .fetch_one(&db.pool)
            .await
            .expect("events");
    assert_eq!(recorded, 3);
    db.drop().await;
}

#[tokio::test]
async fn reload_unlinks_intake_and_uses_the_new_sponsor_without_restarting() {
    let db = Database::create().await;
    let sponsor = db.pair().await;
    let replacement = db.pair().await;
    let (bot_id, session_id) = db.chat(sponsor, "Linked bot").await;
    let store = Store {
        pool: db.pool.clone(),
        events: Events::new(db.pool.clone()),
        platform: "telegram",
        room: "-100".into(),
        sponsor,
        bot_id,
        session_id,
    };
    settings(&db, sponsor, "telegram", None).await;
    assert_eq!(store.room("-100").await, Ok(None));
    let message = || {
        Some(Incoming {
            id: "1".into(),
            text: "current sponsor only".into(),
        })
    };
    assert_eq!(
        store.accept_in(None, message(), Some("2")).await,
        Err(Fault::Conflict)
    );
    store
        .accept_in(None, None, Some("2"))
        .await
        .expect("advance only the polling cursor");
    let auth = crate::auth::Auth::new(db.pool.clone());
    auth.revoke(sponsor).await.expect("revoke initial sponsor");
    settings(&db, replacement, "telegram", Some("-200")).await;
    store
        .accept_in(Some("-200"), message(), Some("3"))
        .await
        .expect("new sponsor");
    let actors: Vec<i64> =
        sqlx::query_scalar("SELECT actor_id FROM croffle.events WHERE kind = 'channel'")
            .fetch_all(&db.pool)
            .await
            .expect("channel actors");
    assert_eq!(actors, [replacement]);
    auth.revoke(replacement)
        .await
        .expect("revoke replacement sponsor");
    assert_eq!(
        store.accept_in(Some("-200"), message(), Some("4")).await,
        Err(Fault::Unauthorized)
    );
    assert_eq!(store.cursor().await, Ok(Some("3".into())));
    db.drop().await;
}
