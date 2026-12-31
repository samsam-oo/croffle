use std::time::Duration;

use serde_json::json;

use super::*;
use croffle_engine_core::testing::Database;

const DESTINATION: &str = "https://login.example.net";
const SOURCE: &str = "https://example.com";

fn item(revision: char, bot: i64) -> Item {
    Item {
        id: revision.to_string().repeat(32),
        name: "Test login".into(),
        origin: SOURCE.into(),
        fields: vec![],
        bots: Some(vec![bot]),
        approval: "auto".into(),
        desktop: false,
        commands: false,
        expires_at: None,
        provider: None,
    }
}

async fn bot(pool: &PgPool, device: i64, name: &str) -> i64 {
    sqlx::query_scalar("INSERT INTO croffle.bots (name, created_by) VALUES ($1, $2) RETURNING id")
        .bind(name)
        .bind(device)
        .fetch_one(pool)
        .await
        .expect("bot")
}

async fn remember(pool: &PgPool, site: &Site) -> Result<(), Fault> {
    let mut tx = pool.begin().await.expect("begin");
    site.remember(&mut tx).await?;
    tx.commit().await.expect("commit");
    Ok(())
}

async fn recheck(pool: &PgPool, site: &Site) -> Result<(), Fault> {
    let mut tx = pool.begin().await.expect("begin");
    site.recheck(&mut tx).await
}

#[test]
fn trust_never_upgrades_ask_or_follows_a_new_revision() {
    let approved = item('a', 3);
    let site = Site::saved(&approved, 3, DESTINATION).expect("trust");
    assert!(site.matches_saved(&approved));
    assert!(!site.matches_saved(&item('b', 3)));

    let mut ask = item('a', 3);
    ask.approval = "ask".into();
    assert!(!site.matches_saved(&ask));
    assert!(!site.matches_saved(&item('a', 4)));
    let refused = |item: &Item, bot, origin| Site::saved(item, bot, origin).err();
    assert_eq!(refused(&ask, 3, DESTINATION), Some(Fault::Forbidden));
    assert_eq!(refused(&approved, 4, DESTINATION), Some(Fault::Forbidden));
    assert_eq!(refused(&approved, 3, SOURCE), Some(Fault::Forbidden));
    for origin in ["http://login.example.net", "https://login.example.net/"] {
        assert_eq!(refused(&approved, 3, origin), Some(Fault::Invalid));
    }
}

#[test]
fn digests_keep_missing_empty_and_adjacent_parts_apart() {
    assert_ne!(digest(&[Some("a"), None]), digest(&[Some("a"), Some("")]));
    assert_ne!(
        digest(&[Some("ab"), Some("c")]),
        digest(&[Some("a"), Some("bc")])
    );
}

#[tokio::test]
async fn records_are_unique_bounded_and_ambiguous_with_a_second_account() {
    let database = Database::create().await;
    let pool = &database.pool;
    let device = database.pair().await;
    let first = bot(pool, device, "First").await;
    let second = bot(pool, device, "Second").await;

    let site = Site::saved(&item('a', first), first, DESTINATION).expect("trust");
    remember(pool, &site).await.expect("remember");
    // The same consent given again has a fresh ID but adds no record.
    let again = Site::saved(&item('a', first), first, DESTINATION).expect("trust");
    remember(pool, &again).await.expect("repeat");
    let found = for_origin(pool, first, DESTINATION).await.expect("sites");
    assert_eq!(found.len(), 1);
    assert_eq!(
        serde_json::to_value(&found[0]).expect("overview"),
        json!({"id":site.id,"bot":first,"origin":DESTINATION,"name":"Test login","source":SOURCE})
    );
    assert_eq!(recheck(pool, &found[0]).await, Ok(()));
    assert_eq!(recheck(pool, &again).await, Err(Fault::Conflict));

    // Neither another bot nor another port makes this one ambiguous.
    for (bot, origin) in [
        (second, DESTINATION),
        (first, "https://login.example.net:8443"),
    ] {
        let other = Site::saved(&item('a', bot), bot, origin).expect("trust");
        remember(pool, &other).await.expect("separate scope");
    }
    assert_eq!(recheck(pool, &site).await, Ok(()));
    let rival = Site::saved(&item('b', first), first, DESTINATION).expect("trust");
    remember(pool, &rival).await.expect("second account");
    assert_eq!(recheck(pool, &site).await, Err(Fault::Conflict));
    revoke(pool, device, &rival.id).await.expect("revoke");
    assert_eq!(recheck(pool, &site).await, Ok(()));
    assert_eq!(revoke(pool, device, &rival.id).await, Err(Fault::Conflict));

    sqlx::query(
        "INSERT INTO croffle.vault_trusted_sites (id, bot, origin, identity, name, source) \
         SELECT lpad(to_hex(n), 32, '0'), $1, 'https://filler.example.net', \
             lpad(to_hex(n), 64, '0'), 'Filler', $2 \
         FROM generate_series(1, $3 - (SELECT count(*) FROM croffle.vault_trusted_sites)) n",
    )
    .bind(second)
    .bind(SOURCE)
    .bind(MAX_SITES)
    .execute(pool)
    .await
    .expect("fill the list");
    assert_eq!(remember(pool, &rival).await, Err(Fault::Limited));
    assert_eq!(remember(pool, &again).await, Ok(()));

    // Records of a deleted bot stay listed and revocable, but add no more.
    sqlx::query("UPDATE croffle.bot_records SET deleted_at = now() WHERE id = $1")
        .bind(first)
        .execute(pool)
        .await
        .expect("delete bot");
    assert_eq!(remember(pool, &again).await, Err(Fault::Forbidden));
    let mut tx = pool.begin().await.expect("begin");
    let listed = list(&mut tx).await.expect("list");
    assert!(listed.iter().any(|entry| entry.id == site.id));
    tx.commit().await.expect("commit");
    assert_eq!(revoke(pool, device, &site.id).await, Ok(()));
    database.drop().await;
}

#[tokio::test]
async fn new_and_revoked_consent_wait_for_a_pinned_dispatch() {
    let database = Database::create().await;
    let pool = &database.pool;
    let device = database.pair().await;
    let bot = bot(pool, device, "Bot").await;
    let site = Site::saved(&item('a', bot), bot, DESTINATION).expect("trust");
    let rival = Site::saved(&item('b', bot), bot, DESTINATION).expect("trust");

    let blocked = Duration::from_millis(200);
    let mut dispatch = pool.begin().await.expect("begin");
    recheck_empty(&mut dispatch, bot, DESTINATION)
        .await
        .expect("no trust yet");
    let mut adding = Box::pin(remember(pool, &site));
    assert!(tokio::time::timeout(blocked, &mut adding).await.is_err());
    dispatch.commit().await.expect("dispatched");
    adding.await.expect("remember");

    let mut dispatch = pool.begin().await.expect("begin");
    assert_eq!(
        recheck_empty(&mut dispatch, bot, DESTINATION).await,
        Err(Fault::Conflict)
    );
    site.recheck(&mut dispatch).await.expect("pinned");
    // Other automatic dispatches don't wait for each other.
    assert_eq!(recheck(pool, &site).await, Ok(()));
    let mut adding = Box::pin(remember(pool, &rival));
    assert!(tokio::time::timeout(blocked, &mut adding).await.is_err());
    dispatch.commit().await.expect("dispatched");
    adding.await.expect("remember");

    let mut dispatch = pool.begin().await.expect("begin");
    rival.remember(&mut dispatch).await.expect("still trusted");
    let mut revoking = Box::pin(revoke(pool, device, &site.id));
    assert!(tokio::time::timeout(blocked, &mut revoking).await.is_err());
    dispatch.commit().await.expect("dispatched");
    revoking.await.expect("revoke");
    assert_eq!(recheck(pool, &site).await, Err(Fault::Conflict));
    assert_eq!(recheck(pool, &rival).await, Ok(()));
    database.drop().await;
}
