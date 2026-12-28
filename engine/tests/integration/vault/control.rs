//! Emergency controls exercised through paired HTTP devices and real passkey ceremonies.

use super::*;
use croffle_engine::db;
use passkey::{PASSKEY, enroll, post, sign};

#[tokio::test]
async fn upgrade_guards_preexisting_profiles_even_without_a_success_record() {
    let db = TestDb::create().await;
    let pool = db.pool().await;
    db::migrator()
        .run_to(117, &pool)
        .await
        .expect("before lock");
    let device = pair(&pool, Kind::Device, 1).await;
    let add = async |name: &str| -> i64 {
        sqlx::query_scalar(
            "INSERT INTO croffle.bots (name, created_by) VALUES ($1, $2) RETURNING id",
        )
        .bind(name)
        .bind(device.id)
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

async fn status_after_restart(setup: &Setup) -> Value {
    let pool = setup.harness.db.pool().await;
    let server = TestServer::start(pool.clone()).await;
    let response = support::request_with_body(
        server.addr(),
        "POST",
        PASSKEY,
        &[
            &format!("Authorization: Bearer {}", setup.device.key),
            "Content-Type: application/json",
        ],
        r#"{"op":"status"}"#,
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
            post(setup, &setup.other.key, VAULT, &lock, 200).await;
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
            post(
                setup,
                key,
                PASSKEY,
                &json!({"op":"begin_registration"}),
                403,
            )
            .await;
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
            let approve =
                json!({"op":"approve_control", "action":"unlock", "epoch":locked["epoch"]});
            assert_eq!(
                device(setup, PASSKEY, Some(&approve)).await["required"],
                false
            );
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
async fn controls_require_fresh_device_and_operation_bound_assertions() {
    isolated(
        "control::controls_require_fresh_device_and_operation_bound_assertions",
        async |setup| {
            let key = &setup.device.key;
            let mut client = enroll(setup).await;
            let lock = json!({"op":"lock"});
            let first = device(setup, VAULT, Some(&lock)).await;
            let challenge =
                |epoch: &Value| json!({"op":"approve_control", "action":"unlock", "epoch":epoch});
            let stale = sign(setup, &mut client, &challenge(&first["epoch"])).await;
            let second = device(setup, VAULT, Some(&lock)).await;
            let status = device(setup, PASSKEY, Some(&json!({"op":"status"}))).await;
            assert_eq!(status["locked"], true);
            assert_eq!(status["epoch"], second["epoch"]);
            post(setup, key, PASSKEY, &challenge(&first["epoch"]), 409).await;
            let mut unlock = json!({"op":"unlock", "epoch":second["epoch"]});
            post(setup, key, VAULT, &unlock, 403).await;
            unlock["passkey"] = stale;
            post(setup, key, VAULT, &unlock, 403).await;
            let approve = challenge(&second["epoch"]);
            unlock["passkey"] = sign(setup, &mut client, &approve).await;
            post(setup, &setup.other.key, VAULT, &unlock, 403).await;
            post(setup, key, VAULT, &unlock, 403).await;
            assert_eq!(device(setup, VAULT, None).await["locked"], true);
            unlock["passkey"] = sign(setup, &mut client, &approve).await;
            let opened = post(setup, key, VAULT, &unlock, 200).await;
            assert_eq!(opened["locked"], false);
            let mut rotate = json!({"op":"rotate_key", "epoch":opened["epoch"]});
            post(setup, key, VAULT, &rotate, 403).await;
            // A valid proof for removing the passkey must not authorize rotation.
            rotate["passkey"] = sign(setup, &mut client, &json!({"op":"begin_removal"})).await;
            post(setup, key, VAULT, &rotate, 403).await;
            let action =
                json!({"op":"approve_control", "action":"rotate_key", "epoch":opened["epoch"]});
            rotate["passkey"] = sign(setup, &mut client, &action).await;
            let rotated = post(setup, key, VAULT, &rotate, 200).await;
            assert_eq!(
                rotated["key_version"],
                opened["key_version"].as_i64().expect("key version") + 1
            );
            post(setup, key, VAULT, &rotate, 409).await;
            rotate["epoch"] = rotated["epoch"].clone();
            post(setup, key, VAULT, &rotate, 403).await;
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
