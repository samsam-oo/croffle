//! One-use decisions, dispatch accounting and revocation while a send is in flight.

use super::*;

async fn save(setup: &Setup, name: &str, bots: &[i64], approval: &str, extra: bool) -> Value {
    let mut fields = vec![password()];
    let mut values = json!({"password": SAVED});
    if extra {
        fields.push(json!({"id":"login", "label":"Login", "kind":"text"}));
        values["login"] = json!("example");
    }
    let create = json!({"op":"save_item", "epoch":0, "item":{
        "id":"", "name":name, "origin":SITE, "fields":fields,
        "bots":bots, "approval":approval, "expires_at":null, "provider":null
    }, "values":values});
    let result = device(setup, VAULT, Some(&create)).await;
    result["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["name"] == name)
        .expect("saved item")["id"]
        .clone()
}

async fn uses(setup: &Setup) -> Vec<(bool, String)> {
    sqlx::query_as(
        "SELECT automatic, outcome FROM croffle.vault_activity \
         WHERE dispatched_at_ms IS NOT NULL AND bot = $1 AND origin = $2 ORDER BY position",
    )
    .bind(setup.bot)
    .bind(SITE)
    .fetch_all(setup.pool())
    .await
    .expect("dispatches eligible for alerts")
}

#[tokio::test]
async fn one_use_selects_only_matching_granted_items_without_changing_grants() {
    isolated("flow::one_use_selects_only_matching_granted_items_without_changing_grants", async |setup| {
        let service = setup.browser.serve();
        let key = &setup.device.key;
        let unassigned = save(setup, "Unassigned", &[], "ask", false).await;
        let wider = save(setup, "Extra field", &[setup.bot], "ask", true).await;
        let exact = save(setup, "Exact match", &[setup.bot], "ask", false).await;
        let before = device(setup, VAULT, None).await;
        let search = format!("/secrets {}", json!({"op":"search", "origin":SITE}));
        let found = setup.execute(&search).await.expect("search");
        assert!(!found.contains("Unassigned") && !found.contains(unassigned.as_str().expect("id")));
        let form = Form::open(setup, &service, false, None).await;
        let listing = device(setup, REQUESTS, None).await;
        let items = listing["requests"][0]["items"].as_array().expect("recommendations");
        assert_eq!(items.iter().map(|item| &item["id"]).collect::<Vec<_>>(), [&exact, &wider]);
        let mut body = json!({"action":"submit", "id":form.id, "item_id":exact});
        denied(setup, key, REQUESTS, &body).await;
        body["once"] = json!(true);
        let mut forged = body.clone();
        forged["item_id"] = unassigned;
        denied(setup, key, REQUESTS, &forged).await;
        let mut manual = form.manual(ONCE);
        manual["once"] = json!(true);
        denied(setup, key, REQUESTS, &manual).await;
        assert!(uses(setup).await.is_empty());
        form.submit(setup, &service, &body, SAVED).await;
        denied(setup, key, REQUESTS, &body).await;
        let after = device(setup, VAULT, None).await;
        assert_eq!(before["items"], after["items"]);
        assert_eq!(after["protected_bots"], json!([setup.bot]));
        assert_eq!(uses(setup).await, [(false, "submitted".to_owned())]);

        // A valid signature for one recommendation cannot approve another.
        let mut client = passkey::enroll(setup).await;
        let next = Form::open(setup, &service, false, None).await;
        let operation = json!({"op":"approve", "id":next.id, "origin":SITE, "item_id":exact, "once":true});
        let proof = passkey::sign(setup, &mut client, &operation).await;
        let changed = json!({"action":"submit", "id":next.id, "item_id":wider, "once":true, "passkey":proof});
        passkey::post(setup, key, REQUESTS, &changed, 403).await;
        device(setup, REQUESTS, Some(&json!({"action":"cancel", "id":next.id}))).await;
        let text = finished(next.call).await.expect("cancelled");
        assert_eq!(serde_json::from_str::<Value>(&text).expect("outcome"), json!({"status":"cancelled"}));
        assert_eq!(uses(setup).await, [(false, "submitted".to_owned())]);
        service.idle().await;
    }).await;
}

#[tokio::test]
async fn old_snapshot_cannot_authorize_auto_after_unlock() {
    isolated("flow::old_snapshot_cannot_authorize_auto_after_unlock", async |setup| {
        let service = setup.browser.serve();
        let id = save(setup, "Automatic", &[setup.bot], "auto", false).await;
        let prompt = json!({"op":"request", "title":"Sign in", "origin":SITE, "item_id":id,
            "fields":[{"id":"password", "kind":"password", "label":"Password", "target":"password"}]});
        let action = format!("/secrets {prompt}");
        snapshot(setup, &service, BINDING).await;
        let locked = device(setup, VAULT, Some(&json!({"op":"lock"}))).await;
        device(setup, VAULT, Some(&json!({"op":"unlock", "epoch":locked["epoch"]}))).await;
        assert_eq!(setup.execute(&action).await, Err(Fault::Conflict));
        assert!(uses(setup).await.is_empty());
        snapshot(setup, &service, BINDING).await;
        let call = setup.spawn(setup.turn, &action);
        let args = json!({"bot_id":setup.bot, "origin":SITE, "binding":BINDING, "inputs":[["password",SAVED]]});
        service.submission(&args, Some(ONCE)).await;
        let text = finished(call).await.expect("failure status only");
        private_free(&text);
        assert_eq!(serde_json::from_str::<Value>(&text).expect("outcome"), json!({"status":"failed"}));
        assert_eq!(uses(setup).await, [(true, "failed".to_owned())]);
        assert_eq!(device(setup, VAULT, None).await["protected_bots"], json!([setup.bot]));
        service.idle().await;
    }).await;
}

#[tokio::test]
async fn a_lost_browser_without_a_write_does_not_raise_a_use_alert() {
    isolated(
        "flow::a_lost_browser_without_a_write_does_not_raise_a_use_alert",
        async |setup| {
            let service = setup.browser.serve();
            let form = Form::open(setup, &service, false, None).await;
            drop(service);
            device(setup, REQUESTS, Some(&form.manual(ONCE))).await;
            let text = finished(form.call).await.expect("closed browser");
            assert_eq!(
                serde_json::from_str::<Value>(&text).expect("outcome"),
                json!({"status":"failed"})
            );
            assert!(uses(setup).await.is_empty());
            assert_eq!(
                device(setup, VAULT, None).await["protected_bots"],
                json!([setup.bot])
            );
        },
    )
    .await;
}

async fn wait_for_dispatch(setup: &Setup, form: &Form) {
    tokio::time::timeout(WAIT, async {
        loop {
            if uses(setup)
                .await
                .last()
                .is_some_and(|(automatic, outcome)| !automatic && outcome == "dispatched")
            {
                return;
            }
            assert!(!form.call.is_finished(), "dispatch never started");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("dispatch recorded before acknowledgement");
}

#[tokio::test]
async fn abort_after_write_keeps_the_browser_protected_and_use_visible() {
    isolated("flow::abort_after_write_keeps_the_browser_protected_and_use_visible", async |setup| {
        let service = setup.browser.serve();
        let form = Form::open(setup, &service, true, None).await;
        let mut body = form.manual(ONCE);
        body["save"] = json!(true);
        device(setup, REQUESTS, Some(&body)).await;
        wait_for_dispatch(setup, &form).await;
        form.call.abort();
        assert!(form.call.await.expect_err("turn cancelled").is_cancelled());
        let args = json!({"bot_id":setup.bot, "origin":SITE, "binding":BINDING, "inputs":[["password",ONCE]]});
        service.submission(&args, None).await;
        let state = device(setup, VAULT, None).await;
        assert_eq!(state["items"], json!([]));
        assert_eq!(state["protected_bots"], json!([setup.bot]));
        assert_eq!(uses(setup).await, [(false, "dispatched".to_owned())]);
    }).await;
}

#[tokio::test]
async fn lock_or_new_enrollment_before_browser_reply_prevents_saving() {
    isolated("flow::lock_or_new_enrollment_before_browser_reply_prevents_saving", async |setup| {
        let service = setup.browser.serve();
        let args = json!({"bot_id":setup.bot, "origin":SITE, "binding":BINDING, "inputs":[["password",ONCE]]});
        for enroll in [false, true] {
            let form = Form::open(setup, &service, true, None).await;
            let mut body = form.manual(ONCE);
            body["save"] = json!(true);
            device(setup, REQUESTS, Some(&body)).await;
            // Leave the socket unanswered until the authorization transaction
            // is committed. The service may have the values; storage must not.
            wait_for_dispatch(setup, &form).await;
            assert_eq!(device(setup, VAULT, None).await["protected_bots"], json!([setup.bot]));
            if enroll {
                passkey::enroll(setup).await;
            } else {
                let locked = device(setup, VAULT, Some(&json!({"op":"lock"}))).await;
                device(setup, VAULT, Some(&json!({"op":"unlock", "epoch":locked["epoch"]}))).await;
            }
            service.submission(&args, None).await;
            let text = finished(form.call).await.expect("save refused");
            assert_eq!(serde_json::from_str::<Value>(&text).expect("outcome"), json!({"status":"failed"}));
            assert_eq!(device(setup, VAULT, None).await["items"], json!([]));
            sealed(setup, 0).await;
        }
        assert_eq!(uses(setup).await, [(false, "failed".to_owned()), (false, "failed".to_owned())]);
        service.idle().await;
    }).await;
}
