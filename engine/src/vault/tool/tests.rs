use super::*;

const ID: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

#[test]
fn template_parser_is_strict_and_preserves_literal_concatenation() {
    let input = format!("prefix:<vault:{ID}:user|url>:<vault:{ID}:pass>:suffix");
    let (inputs, refs) = templates(&[&input, "literal"]).expect("templates");
    assert_eq!(refs.len(), 2);
    assert_eq!(inputs[0].occurrences.len(), 2);
    assert_eq!(inputs[1].template, "literal");
    assert!(marked(&input));
    assert!(!marked("literal"));
    for token in [
        format!("vault:{}:key", "A".repeat(32)),
        format!("vault:{ID}:key|unknown"),
        format!("vault:{ID}:key|url|base64"),
        format!("vault:{ID}:key|join"),
        format!("vault:{ID}:key|basic"),
        format!("vault:{ID}:user:pass"),
        format!("vault:{ID}:user:pass|url"),
        format!("vault:{ID}:user:pass|bearer"),
        format!("vault:{ID}:user:user|join"),
        format!("vault:{ID}:user:pass:extra|join"),
        format!("vault:{ID}:key\n"),
        format!("login:{ID}:custom"),
    ] {
        assert!(matches!(parse(&token), Err(Fault::Invalid)));
    }
    for token in [
        format!("vault:{ID}:key"),
        format!("vault:{ID}:user:pass|join"),
        format!("vault:{ID}:user:pass|base64"),
        format!("vault:{ID}:user:pass|basic"),
        format!("login:{ID}:username:password|basic"),
        format!("login:{ID}:code"),
    ] {
        assert!(parse(&token).is_ok());
    }
    assert!(matches!(
        templates(&[&format!("<vault:{ID}:key")]),
        Err(Fault::Invalid)
    ));
    assert!(matches!(templates(&["literal"]), Err(Fault::Invalid)));
    let too_many = format!("<vault:{ID}:key>").repeat(MAX_REFERENCES + 1);
    assert!(matches!(templates(&[&too_many]), Err(Fault::Limited)));
}

#[test]
fn masks_cover_raw_joined_encoded_and_complete_header_values() {
    let mut masks = Vec::new();
    let value =
        transform(Transform::Basic, &["test-user", "test:pass/é"], &mut masks).expect("basic");
    let joined = "test-user:test:pass/é";
    assert_eq!(value, format!("Basic {}", STANDARD.encode(joined)));
    for expected in [
        "test-user".to_owned(),
        "test:pass/é".to_owned(),
        joined.to_owned(),
        STANDARD.encode("test-user"),
        STANDARD.encode("test:pass/é"),
        STANDARD.encode(joined),
        url(joined),
        value.clone(),
        STANDARD.encode(&value),
        url(&value),
    ] {
        assert!(masks.contains(&expected));
    }
    let count = masks.len();
    transform(Transform::Basic, &["test-user", "test:pass/é"], &mut masks).expect("same");
    assert_eq!(masks.len(), count, "deduplicated");
    assert_eq!(url("a b/+é~"), "a%20b%2F%2B%C3%A9~");
    assert_eq!(
        transform(Transform::Bearer, &["test-token"], &mut masks).expect("bearer"),
        "Bearer test-token"
    );
    assert_eq!(
        transform(Transform::Base64, &["user", "pass"], &mut masks).expect("base64"),
        "dXNlcjpwYXNz"
    );
    assert_eq!(
        transform(Transform::Join, &["user", "pass"], &mut masks).expect("join"),
        "user:pass"
    );
    for control in ["test\rvalue", "test\nvalue", "test\0value", "test\tvalue"] {
        for operation in [Transform::Basic, Transform::Bearer] {
            assert_eq!(
                transform(operation, &[control], &mut masks),
                Err(Fault::Invalid)
            );
        }
    }
    let oversized = "x".repeat(MAX_MASK_BYTES + 1);
    assert_eq!(add_mask(&mut masks, &oversized), Err(Fault::Limited));
}

fn item(bot: i64) -> Item {
    Item {
        id: ID.into(),
        name: "Command key".into(),
        origin: String::new(),
        fields: vec![Field {
            id: "key".into(),
            label: "Key".into(),
            kind: "api_key".into(),
        }],
        bots: Some(vec![bot]),
        approval: "ask".into(),
        desktop: false,
        commands: true,
        expires_at: None,
        provider: None,
    }
}

#[test]
fn command_grants_are_explicit_expiring_and_separate_from_other_destinations() {
    let mut entry = item(3);
    assert!(super::super::validate_item(&entry).is_ok());
    assert!(access::command_granted(entry.clone(), None, 3, 99).is_some());
    assert!(access::command_granted(entry.clone(), None, 4, 99).is_none());
    assert!(access::desktop_granted(entry.clone(), None, 3, 99).is_none());
    assert!(access::granted(entry.clone(), None, 3, "https://example.com", 99).is_none());
    assert!(
        access::other_granted(
            entry.clone(),
            None,
            3,
            "https://example.com",
            &entry.fields,
            99
        )
        .is_none()
    );
    entry.expires_at = Some(100);
    assert!(access::command_granted(entry.clone(), None, 3, 99).is_some());
    assert!(access::command_granted(entry.clone(), None, 3, 100).is_none());
    entry.bots = None;
    assert!(access::command_granted(entry.clone(), None, 99, 99).is_some());
    entry.commands = false;
    assert!(access::command_granted(entry.clone(), None, 3, 99).is_none());
    entry.commands = true;
    entry.origin = "https://example.com".into();
    assert_eq!(super::super::validate_item(&entry), Err(Fault::Invalid));
    assert!(access::command_granted(entry, None, 3, 99).is_none());

    let old = serde_json::to_value(item(3)).expect("metadata");
    let mut old = old.as_object().expect("object").clone();
    old.remove("commands");
    let old: Item = serde_json::from_value(old.into()).expect("old metadata");
    assert!(!old.commands);
    assert!(
        serde_json::to_value(old)
            .expect("metadata")
            .get("commands")
            .is_none()
    );
}

#[test]
fn command_links_preserve_provider_inheritance_and_intersection() {
    let mut entry = item(3);
    let mut provider = Provider {
        id: "b".repeat(32),
        name: "Connection".into(),
        kind: "op".into(),
        node: None,
        bots: Some(vec![4]),
        fields: Vec::new(),
    };
    entry.provider = Some(provider.id.clone());
    let grant = access::command_granted(entry.clone(), Some(&provider), 4, 1).expect("inherited");
    assert_eq!(grant.bots, Some(vec![4]));
    assert_eq!(grant.approval, "auto");
    assert!(access::command_granted(entry.clone(), Some(&provider), 3, 1).is_none());
    assert!(access::command_granted(entry.clone(), None, 4, 1).is_none());
    provider.kind = "bws".into();
    assert!(access::command_granted(entry.clone(), Some(&provider), 4, 1).is_none());
    provider.bots = None;
    assert!(access::command_granted(entry.clone(), Some(&provider), 3, 1).is_some());
    provider.kind = "dcli".into();
    assert!(access::command_granted(entry, Some(&provider), 3, 1).is_none());
}

async fn revision_for(pool: &PgPool) -> String {
    sqlx::query_scalar("SELECT public_id FROM croffle.vault_index WHERE id = $1")
        .bind(ID)
        .fetch_one(pool)
        .await
        .expect("revision")
}

async fn prepare(pool: &PgPool, nodes: &Hub, device: i64, bot: i64) -> Result<Plan, Fault> {
    let revision = revision_for(pool).await;
    let input = format!("<vault:{revision}:key>");
    Plan::prepare(pool, nodes, device, bot, Destination::Node, &[&input]).await
}

#[tokio::test]
async fn plans_recheck_consent_device_epoch_expiry_and_revisions_without_opening_values() {
    let database = croffle_engine_core::testing::Database::create().await;
    let pool = &database.pool;
    let device = database.pair().await;
    let bot: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.bots (name, created_by) VALUES ('Tool bot', $1) RETURNING id",
    )
    .bind(device)
    .fetch_one(pool)
    .await
    .expect("bot");
    let registry = std::sync::Arc::new(crate::accounts::Registry::default());
    let _binding = crate::accounts::Accounts::new(pool.clone(), pool.clone(), &registry, None);
    let nodes = Hub::default();
    let entry = item(bot);
    // Deliberately no sealed file: preflight and final authorization are
    // metadata-only, and an unapproved read must fail before file access.
    sqlx::query("INSERT INTO croffle.vault_entries (id, kind, metadata, generation) VALUES ($1, 'item', $2, $1 || $1)")
        .bind(ID).bind(serde_json::to_string(&entry).expect("metadata")).execute(pool).await.expect("entry");
    let mut plan = prepare(pool, &nodes, device, bot)
        .await
        .expect("metadata preflight");
    assert!(plan.requires_approval());
    assert!(matches!(
        plan.resolve(pool, &nodes, device).await,
        Err(Fault::Forbidden)
    ));
    let mut tx = pool.begin().await.expect("transaction");
    assert_eq!(plan.authorize(&mut tx, device).await, Err(Fault::Forbidden));
    tx.rollback().await.expect("rollback");
    plan.approved();
    let mut tx = pool.begin().await.expect("transaction");
    plan.authorize(&mut tx, device)
        .await
        .expect("dispatch authorized");
    tx.commit().await.expect("commit");
    let notice: (String, String, bool) =
        sqlx::query_as("SELECT origin, outcome, automatic FROM croffle.vault_activity")
            .fetch_one(pool)
            .await
            .expect("notice");
    assert_eq!(notice, ("command".into(), "dispatched".into(), false));

    sqlx::query(
        "UPDATE croffle.vault_control SET locked = true, epoch = epoch + 1 WHERE singleton",
    )
    .execute(pool)
    .await
    .expect("lock");
    let mut tx = pool.begin().await.expect("transaction");
    assert_eq!(plan.authorize(&mut tx, device).await, Err(Fault::Conflict));
    tx.rollback().await.expect("rollback");
    sqlx::query("UPDATE croffle.vault_control SET locked = false WHERE singleton")
        .execute(pool)
        .await
        .expect("unlock");
    let mut tx = pool.begin().await.expect("transaction");
    assert_eq!(plan.authorize(&mut tx, device).await, Err(Fault::Conflict));
    tx.rollback().await.expect("rollback");

    let mut plan = prepare(pool, &nodes, device, bot).await.expect("new epoch");
    plan.approved();
    sqlx::query("UPDATE croffle.vault_entries SET generation = repeat('b',64) WHERE id = $1")
        .bind(ID)
        .execute(pool)
        .await
        .expect("replace revision");
    let mut tx = pool.begin().await.expect("transaction");
    assert_eq!(plan.authorize(&mut tx, device).await, Err(Fault::Conflict));
    tx.rollback().await.expect("rollback");

    let mut expired = entry.clone();
    expired.expires_at = Some(1);
    sqlx::query("UPDATE croffle.vault_entries SET metadata = $2 WHERE id = $1")
        .bind(ID)
        .bind(serde_json::to_string(&expired).expect("metadata"))
        .execute(pool)
        .await
        .expect("expire");
    assert!(matches!(
        prepare(pool, &nodes, device, bot).await,
        Err(Fault::Forbidden)
    ));
    sqlx::query("UPDATE croffle.vault_entries SET metadata = $2 WHERE id = $1")
        .bind(ID)
        .bind(serde_json::to_string(&entry).expect("metadata"))
        .execute(pool)
        .await
        .expect("restore");
    assert!(matches!(
        prepare(pool, &nodes, device, bot + 1).await,
        Err(Fault::Forbidden)
    ));
    let mut plan = prepare(pool, &nodes, device, bot).await.expect("restored");
    plan.approved();
    assert!(matches!(
        plan.resolve(pool, &nodes, device + 10000).await,
        Err(Fault::Unauthorized | Fault::Forbidden)
    ));
    let provider = Provider {
        id: "c".repeat(32),
        name: "Connection".into(),
        kind: "op".into(),
        node: None,
        bots: None,
        fields: Vec::new(),
    };
    sqlx::query(
        "INSERT INTO croffle.vault_entries (id, kind, metadata, generation) \
         VALUES ($1, 'provider', $2, $1 || $1)",
    )
    .bind(&provider.id)
    .bind(serde_json::to_string(&provider).expect("provider"))
    .execute(pool)
    .await
    .expect("connection");
    let mut linked = entry;
    linked.provider = Some(provider.id.clone());
    linked.bots = Some(Vec::new());
    sqlx::query("UPDATE croffle.vault_entries SET metadata = $2 WHERE id = $1")
        .bind(ID)
        .bind(serde_json::to_string(&linked).expect("link"))
        .execute(pool)
        .await
        .expect("linked grant");
    let inherited = prepare(pool, &nodes, device, bot)
        .await
        .expect("inherited grant");
    assert!(!inherited.requires_approval());
    let mut tx = pool.begin().await.expect("transaction");
    inherited
        .authorize(&mut tx, device)
        .await
        .expect("automatic dispatch");
    tx.commit().await.expect("commit");
    let automatic: bool = sqlx::query_scalar(
        "SELECT automatic FROM croffle.vault_activity ORDER BY position DESC LIMIT 1",
    )
    .fetch_one(pool)
    .await
    .expect("automatic notice");
    assert!(automatic);

    let provider_revision: String =
        sqlx::query_scalar("SELECT public_id FROM croffle.vault_index WHERE id = $1")
            .bind(&provider.id)
            .fetch_one(pool)
            .await
            .expect("provider revision");
    let template = format!("<login:{provider_revision}:username:password|basic>");
    assert!(matches!(
        Plan::prepare(pool, &nodes, device, bot, Destination::Node, &[&template]).await,
        Err(Fault::Forbidden)
    ));
    let live = Plan::prepare(
        pool,
        &nodes,
        device,
        bot,
        Destination::Site("https://example.com"),
        &[&template],
    )
    .await
    .expect("live metadata preflight without external calls");
    assert!(!live.requires_approval());
    let mut tx = pool.begin().await.expect("transaction");
    live.authorize(&mut tx, device)
        .await
        .expect("live dispatch without approval");
    tx.rollback().await.expect("rollback");

    let revoked = Provider {
        bots: Some(Vec::new()),
        ..provider
    };
    sqlx::query("UPDATE croffle.vault_entries SET metadata = $2 WHERE id = $1")
        .bind(&revoked.id)
        .bind(serde_json::to_string(&revoked).expect("revoke"))
        .execute(pool)
        .await
        .expect("revoke provider");
    let mut tx = pool.begin().await.expect("transaction");
    assert_eq!(
        inherited.authorize(&mut tx, device).await,
        Err(Fault::Conflict)
    );
    tx.rollback().await.expect("rollback");
    assert!(matches!(
        prepare(pool, &nodes, device, bot).await,
        Err(Fault::Forbidden)
    ));
    database.drop().await;
}
