//! Emergency controls exercised through paired HTTP devices.

use super::*;
use croffle_engine::db;

#[tokio::test]
async fn upgrade_guards_preexisting_profiles_even_without_a_success_record() {
    let db = TestDb::create().await;
    let pool = db.pool().await;
    db::migrator()
        .run_to(117, pool.raw())
        .await
        .expect("before lock");
    let device: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.devices (kind, key_hash) \
         VALUES ('device', decode(repeat('de', 32), 'hex')) RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("legacy device");
    let add = async |name: &str| -> i64 {
        sqlx::query_scalar(
            "INSERT INTO croffle.bots (name, created_by) VALUES ($1, $2) RETURNING id",
        )
        .bind(name)
        .bind(device)
        .fetch_one(&pool)
        .await
        .expect("bot")
    };
    let viewer = add("No audit history").await;
    let failed = add("No acknowledgement").await;
    sqlx::query(
        "INSERT INTO croffle.vault_activity (bot, origin, outcome) VALUES ($1, $2, 'failed')",
    )
    .bind(failed)
    .bind(SITE)
    .execute(&pool)
    .await
    .expect("uncertain dispatch");
    db::migrate(&pool).await.expect("upgrade");
    add("Fresh profile").await;
    let protected: Vec<i64> =
        sqlx::query_scalar("SELECT bot FROM croffle.vault_protected_browsers ORDER BY bot")
            .fetch_all(&pool)
            .await
            .expect("protected profiles");
    assert_eq!(protected, [viewer, failed]);
    pool.close().await;
    db.drop_database().await;
}

#[tokio::test]
async fn upgrade_discards_enrollment_and_invalidates_pending_work_without_unlocking() {
    let db = TestDb::create().await;
    let pool = db.pool().await;
    db::migrator()
        .run_to(119, pool.raw())
        .await
        .expect("before removal");
    sqlx::query("UPDATE croffle.vault_passkey SET credential = '{}'::jsonb")
        .execute(&pool)
        .await
        .expect("previous enrollment");
    sqlx::query("UPDATE croffle.vault_control SET locked = true, epoch = 7")
        .execute(&pool)
        .await
        .expect("locked workspace");
    db::migrate(&pool).await.expect("upgrade");
    let state: (bool, i64, bool) = sqlx::query_as(
        "SELECT locked, epoch, to_regclass('croffle.vault_passkey') IS NULL \
         FROM croffle.vault_control WHERE singleton",
    )
    .fetch_one(&pool)
    .await
    .expect("upgraded control");
    assert_eq!(state, (true, 8, true));
    pool.close().await;
    db.drop_database().await;
}

#[tokio::test]
async fn upgrade_removes_templates_without_changing_linked_items_or_providers() {
    let db = TestDb::create().await;
    let pool = db.pool().await;
    db::migrator()
        .run_to(120, pool.raw())
        .await
        .expect("before template removal");
    let provider = "a".repeat(32);
    let item = "b".repeat(32);
    let template = "c".repeat(32);
    let fields = json!([{"id":"account_number", "label":"Account number", "kind":"text"}]);
    sqlx::query(
        "INSERT INTO croffle.vault_entries (id, kind, metadata, generation) VALUES \
         ($1, 'provider', $2, repeat('a', 64)), \
         ($3, 'item', $4, repeat('b', 64)), \
         ($5, 'template', $6, NULL)",
    )
    .bind(&provider)
    .bind(
        json!({"id":provider, "name":"Work", "kind":"op", "node":null, "bots":[],
        "fields":[{"id":"token", "label":"Service account token", "kind":"api_key"}]})
        .to_string(),
    )
    .bind(&item)
    .bind(
        json!({"id":item, "name":"Billing", "origin":SITE, "fields":fields,
        "bots":[], "approval":"ask", "expires_at":null, "provider":provider})
        .to_string(),
    )
    .bind(&template)
    .bind(json!({"id":template, "name":"Account", "fields":fields}).to_string())
    .execute(&pool)
    .await
    .expect("legacy entries");

    // Metadata is authenticated byte for byte. Include the public revisions
    // and provider link as well as the sealed file generations.
    let entries = async || {
        sqlx::query_scalar::<_, String>(
            "SELECT to_jsonb(v)::text FROM croffle.vault_index v \
             WHERE kind <> 'template' ORDER BY id",
        )
        .fetch_all(&pool)
        .await
        .expect("sealed entries")
    };
    let before = entries().await;
    db::migrate(&pool).await.expect("upgrade");
    assert_eq!(entries().await, before);
    let kinds: Vec<String> =
        sqlx::query_scalar("SELECT kind FROM croffle.vault_entries ORDER BY kind")
            .fetch_all(&pool)
            .await
            .expect("remaining entries");
    assert_eq!(kinds, ["item", "provider"]);
    pool.close().await;
    db.drop_database().await;
}

async fn status_after_restart(setup: &Setup) -> Value {
    let admin = setup.harness.db.pool().await;
    let pool = db::runtime(&admin).await.expect("restart scoped runtime");
    admin.close().await;
    let server = TestServer::start(pool.clone()).await;
    let response = support::request(
        server.addr(),
        "GET",
        VAULT,
        &[&format!("Authorization: Bearer {}", setup.device.key)],
    )
    .await;
    server.stop().await;
    pool.close().await;
    private_free(&response.body);
    accounts::parsed(response, 200)
}

#[tokio::test]
async fn lock_closes_live_forms_and_unlock_does_not_restore_stale_authority() {
    isolated(
        "control::lock_closes_live_forms_and_unlock_does_not_restore_stale_authority",
        async |setup| {
            let member = Device::owner(&setup.harness).await.invite("bob").await;
            let service = setup.browser.serve();
            let key = &setup.device.key;
            let save = json!({"op":"save_item", "epoch":0, "item":{
                "id":"", "name":"Login", "origin":SITE, "fields":[password()],
                "bots":[setup.bot], "approval":"ask", "expires_at":null, "provider":null
            }, "values":{"password":SAVED}});
            let before = device(setup, VAULT, Some(&save)).await;
            let form = Form::open(setup, &service, true, None).await;
            let mut reply = form.manual(ONCE);
            reply["save"] = json!(true);
            let lock = json!({"op":"lock"});
            assert_eq!(
                request(setup, Some(&setup.other.key), VAULT, Some(&lock))
                    .await
                    .status,
                200
            );
            assert!(matches!(finished(form.call).await, Err(Fault::Conflict)));
            assert_eq!(device(setup, REQUESTS, None).await["requests"], json!([]));
            let locked = device(setup, VAULT, None).await;
            assert_eq!(locked["locked"], true);
            assert_ne!(locked["epoch"], before["epoch"]);
            let restarted = status_after_restart(setup).await;
            assert_eq!(restarted["locked"], true);
            assert_eq!(restarted["epoch"], locked["epoch"]);
            assert_eq!(locked["items"], before["items"]);
            assert_eq!(member.get(VAULT).await["locked"], false);
            let search = format!("/secrets {}", json!({"op":"search", "origin":SITE}));
            assert!(matches!(
                setup.execute(&search).await,
                Err(Fault::Forbidden)
            ));
            let mut current = save.clone();
            current["epoch"] = locked["epoch"].clone();
            denied(setup, key, VAULT, &current).await;
            denied(setup, key, REQUESTS, &reply).await;
            denied(
                setup,
                key,
                VAULT,
                &json!({"op":"rotate_key", "epoch":locked["epoch"]}),
            )
            .await;
            let revoke = json!({"op":"delete_item", "id":before["items"][0]["id"]});
            let revoked = device(setup, VAULT, Some(&revoke)).await;
            assert_eq!(revoked["items"], json!([]));
            assert_eq!(revoked["locked"], true);
            let unlock = json!({"op":"unlock", "epoch":locked["epoch"]});
            let after = device(setup, VAULT, Some(&unlock)).await;
            assert_eq!(after["locked"], false);
            assert_ne!(after["epoch"], locked["epoch"]);
            denied(setup, key, REQUESTS, &reply).await;
            denied(setup, key, VAULT, &save).await;
            denied(setup, key, VAULT, &current).await;
            denied(setup, key, VAULT, &unlock).await;
            sealed(setup, 0).await;
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn controls_require_an_active_device_and_the_latest_epoch() {
    isolated(
        "control::controls_require_an_active_device_and_the_latest_epoch",
        async |setup| {
            let key = &setup.device.key;
            // Removed controls stay absent, even when given a legacy body.
            let path = "/api/vault/passkey";
            support::request(
                setup.harness.addr(),
                "POST",
                path,
                &[&format!("Authorization: Bearer {key}")],
            )
            .await
            .assert_json(404, r#"{"error":"not_found"}"#);
            let old = json!({"op":"begin_registration"});
            request(setup, Some(key), path, Some(&old))
                .await
                .assert_json(404, r#"{"error":"not_found"}"#);
            let lock = json!({"op":"lock"});
            let first = device(setup, VAULT, Some(&lock)).await;
            let second = device(setup, VAULT, Some(&lock)).await;
            let stale = json!({"op":"unlock", "epoch":first["epoch"]});
            denied(setup, key, VAULT, &stale).await;
            let unlock = json!({"op":"unlock", "epoch":second["epoch"]});
            let mut old_unlock = unlock.clone();
            old_unlock["passkey"] = Value::Null;
            denied(setup, key, VAULT, &old_unlock).await;
            Auth::new(setup.pool().clone())
                .revoke(setup.other.id)
                .await
                .expect("revoke device");
            denied(setup, &setup.other.key, VAULT, &unlock).await;
            assert_eq!(device(setup, VAULT, None).await["locked"], true);
            let opened = device(setup, VAULT, Some(&unlock)).await;
            assert_eq!(opened["locked"], false);
            let rotate = json!({"op":"rotate_key", "epoch":opened["epoch"]});
            denied(setup, &setup.other.key, VAULT, &rotate).await;
            let rotated = device(setup, VAULT, Some(&rotate)).await;
            assert_eq!(
                rotated["key_version"],
                opened["key_version"].as_i64().expect("key version") + 1
            );
            denied(setup, key, VAULT, &rotate).await;
            assert_eq!(
                device(setup, VAULT, None).await["key_version"],
                rotated["key_version"]
            );
        },
    )
    .await;
}

#[tokio::test]
async fn rotating_sealed_references_never_consults_the_reader_or_other_accounts() {
    isolated(
        "control::rotating_sealed_references_never_consults_the_reader_or_other_accounts",
        async |setup| {
            let member = Device::owner(&setup.harness).await.invite("bob").await;
            let member_before = member.get(VAULT).await;
            let create = json!({"op":"save_provider", "epoch":0, "provider":{
                "id":"", "name":"Work", "kind":"op", "node":null, "bots":[setup.bot],
                "fields":[{"id":"token", "label":"Service account token", "kind":"api_key"}]
            }, "values":{"token":TOKEN}});
            let provider = device(setup, VAULT, Some(&create)).await;
            let id = &provider["providers"][0]["id"];
            let item = json!({"op":"save_item", "epoch":0, "item":{
                "id":"", "name":"Login", "origin":SITE, "fields":[password()],
                "bots":[setup.bot], "approval":"ask", "expires_at":null, "provider":id
            }, "values":{"password":REFERENCE}});
            let before = device(setup, VAULT, Some(&item)).await;
            let rotate = json!({"op":"rotate_key", "epoch":before["epoch"]});
            let after = device(setup, VAULT, Some(&rotate)).await;
            assert_ne!(after["key_version"], before["key_version"]);
            let new_id = &after["providers"][0]["id"];
            assert_ne!(new_id, id);
            assert_eq!(&after["items"][0]["provider"], new_id);
            assert_ne!(after["items"][0]["id"], before["items"][0]["id"]);
            assert_eq!(after["provider_states"][new_id.as_str().expect("provider id")], "untested");
            // Reading both re-sealed files through edits must succeed; stale
            // revisions must not work even with the new epoch.
            let mut edit = json!({"op":"save_item", "epoch":after["epoch"], "item":before["items"][0], "values":{}});
            denied(setup, &setup.device.key, VAULT, &edit).await;
            edit["item"] = after["items"][0].clone();
            device(setup, VAULT, Some(&edit)).await;
            let edit = json!({"op":"save_provider", "epoch":after["epoch"], "provider":after["providers"][0], "values":{}});
            device(setup, VAULT, Some(&edit)).await;
            assert_eq!(member.get(VAULT).await["key_version"], member_before["key_version"]);
            sealed(setup, 2).await;
        },
    )
    .await;
}
