//! One-use decisions, dispatch accounting and revocation while a send is in flight.

use super::super::manage_tools::caused;
use super::*;

pub(super) async fn save(
    setup: &Setup,
    name: &str,
    bots: &[i64],
    approval: &str,
    extra: bool,
) -> Value {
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

pub(super) async fn uses(setup: &Setup) -> Vec<(bool, String)> {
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
async fn secure_form_use_is_always_audited_but_only_opted_in_uses_have_notices() {
    isolated(
        "flow::secure_form_use_is_always_audited_but_only_opted_in_uses_have_notices",
        async |setup| {
            let service = setup.browser.serve();
            for (enabled, expected) in [(None, 0), (Some(true), 1), (Some(false), 0)] {
                if let Some(enabled) = enabled {
                    device(
                        setup,
                        "/api/notifications/security",
                        Some(&json!({"enabled":enabled})),
                    )
                    .await;
                }
                let form = Form::open(setup, &service, false, None).await;
                let args = json!({"bot_id":setup.bot,"origin":SITE,"binding":BINDING,
                    "inputs":[["password",ONCE]]});
                let body = form.manual(ONCE);
                tokio::join!(
                    device(setup, REQUESTS, Some(&body)),
                    service.submission(&args, None)
                );
                assert_outcome(setup, form.call, "submitted").await;
                let inbox = device(setup, "/api/inbox", None).await;
                assert_eq!(inbox["items"].as_array().expect("notices").len(), expected);
            }
            assert_eq!(uses(setup).await, vec![(false, "submitted".to_owned()); 3]);
            device(
                setup,
                "/api/notifications/security",
                Some(&json!({"enabled":true})),
            )
            .await;
            let inbox = device(setup, "/api/inbox", None).await;
            let items = inbox["items"].as_array().expect("notices");
            assert_eq!(items.len(), 1);
            assert_eq!(items[0]["kind"], "vault");
            assert_eq!(items[0]["title"], "A bot used a secure form");
            let response = request(
                setup,
                Some(&setup.device.key),
                "/api/notifications/preview",
                Some(&json!({"item":items[0]["id"]})),
            )
            .await;
            assert_eq!(response.status, 400);
        },
    )
    .await;
}

#[tokio::test]
async fn direct_password_to_text_requires_consent_even_for_an_explicit_auto_item() {
    isolated(
        "flow::direct_password_to_text_requires_consent_even_for_an_explicit_auto_item",
        async |setup| {
            let service = setup.browser.serve();
            let id = save(setup, "Personal", &[setup.bot], "auto", false).await;
            // Even an exact name match must not release a password into plain text.
            let input = json!({"target":"@fill:1","type":"text","name":"password"});
            let mut prompt = item_request(&id);
            prompt["fields"][0]["target"] = json!("@fill:1");
            direct_snapshot(setup, &service, input.clone()).await;
            let mut wrong_origin = prompt.clone();
            wrong_origin["origin"] = json!(format!("{SITE}:8443"));
            assert_eq!(
                setup.execute(&format!("/secrets {wrong_origin}")).await,
                Err(Fault::Forbidden)
            );

            direct_snapshot(setup, &service, input).await;
            let (form, card) = Form::pending(setup, &prompt).await;
            assert_eq!(card["direct"], true);
            assert_eq!(card["fields"][0]["target"], "@fill:1");
            assert_eq!(card["fields"][0]["input_type"], "text");
            assert_eq!(card["fields"][0]["input_name"], "password");
            let mut body = json!({"action":"submit","id":form.id,"item_id":id,"once":true});
            let key = &setup.device.key;
            denied(setup, key, REQUESTS, &body).await;
            body["direct"] = json!(false);
            denied(setup, key, REQUESTS, &body).await;
            body["direct"] = json!(true);
            body["once"] = json!(false);
            denied(setup, key, REQUESTS, &body).await;
            assert!(uses(setup).await.is_empty());
            body["once"] = json!(true);
            let args = json!({"bot_id":setup.bot,"origin":SITE,"binding":BINDING,
                "inputs":[["@fill:1",SAVED]]});
            tokio::join!(
                device(setup, REQUESTS, Some(&body)),
                service.submission(&args, None)
            );
            assert_outcome(setup, form.call, "filled").await;
            denied(setup, key, REQUESTS, &body).await;
            assert_eq!(uses(setup).await, [(false, "submitted".to_owned())]);
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn implicit_saved_login_requires_an_auto_grant() {
    isolated(
        "flow::implicit_saved_login_requires_an_auto_grant",
        async |setup| {
            let service = setup.browser.serve();
            let id = save(setup, "Personal", &[setup.bot], "ask", false).await;
            let form = Form::open(setup, &service, false, None).await;
            let pending = device(setup, REQUESTS, None).await;
            assert_eq!(pending["requests"][0]["items"][0]["id"], id);
            device(
                setup,
                REQUESTS,
                Some(&json!({"action":"cancel", "id":form.id})),
            )
            .await;
            assert_outcome(setup, form.call, "cancelled").await;
            assert!(uses(setup).await.is_empty());

            let mut item = device(setup, VAULT, None).await["items"][0].clone();
            assert_eq!(item["approval"], "ask");
            item["approval"] = json!("auto");
            let edit = json!({"op":"save_item", "epoch":0, "item":item, "values":{}});
            let saved = device(setup, VAULT, Some(&edit)).await;
            auto_password(setup, &service, SAVED).await;
            assert_eq!(device(setup, VAULT, None).await["items"], saved["items"]);
            sealed(setup, 1).await;
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn one_use_selects_only_matching_granted_items_without_changing_grants() {
    isolated(
        "flow::one_use_selects_only_matching_granted_items_without_changing_grants",
        async |setup| {
            let service = setup.browser.serve();
            let key = &setup.device.key;
            let unassigned = save(setup, "Unassigned", &[], "ask", false).await;
            let wider = save(setup, "Extra field", &[setup.bot], "ask", true).await;
            let exact = save(setup, "Exact match", &[setup.bot], "ask", false).await;
            let before = device(setup, VAULT, None).await;
            let search = format!("/secrets {}", json!({"op":"search", "origin":SITE}));
            let found = setup.execute(&search).await.expect("search");
            assert!(
                !found.contains("Unassigned") && !found.contains(unassigned.as_str().expect("id"))
            );
            let form = Form::open(setup, &service, false, None).await;
            let listing = device(setup, REQUESTS, None).await;
            let items = listing["requests"][0]["items"]
                .as_array()
                .expect("recommendations");
            assert_eq!(
                items.iter().map(|item| &item["id"]).collect::<Vec<_>>(),
                [&exact, &wider]
            );
            let mut body = json!({"action":"submit", "id":form.id, "item_id":exact});
            denied(setup, key, REQUESTS, &body).await;
            body["once"] = json!(true);
            let mut direct = body.clone();
            direct["direct"] = json!(true);
            denied(setup, key, REQUESTS, &direct).await;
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

            // An explicit request cannot be retargeted to another eligible item.
            let next = Form::open(setup, &service, false, Some(&exact)).await;
            let changed = json!({"action":"submit", "id":next.id, "item_id":wider, "once":true});
            denied(setup, key, REQUESTS, &changed).await;
            denied(setup, key, REQUESTS, &next.manual(ONCE)).await;
            device(
                setup,
                REQUESTS,
                Some(&json!({"action":"cancel", "id":next.id})),
            )
            .await;
            let text = finished(next.call).await.expect("cancelled");
            assert_eq!(
                serde_json::from_str::<Value>(&text).expect("outcome"),
                json!({"status":"cancelled"})
            );
            assert_eq!(uses(setup).await, [(false, "submitted".to_owned())]);
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn replacing_the_live_turn_invalidates_manual_submission() {
    isolated(
        "flow::replacing_the_live_turn_invalidates_manual_submission",
        async |setup| {
            let service = setup.browser.serve();
            let form = Form::open(setup, &service, false, None).await;
            let mut old = form.manual(ONCE);
            old["passkey"] = Value::Null;
            denied(setup, &setup.device.key, REQUESTS, &old).await;
            setup.update(setup.start, false, HOUR).await;
            denied(setup, &setup.device.key, REQUESTS, &form.manual(ONCE)).await;
            assert!(matches!(finished(form.call).await, Err(Fault::Conflict)));

            // Whatever started a turn, only its own device's calls count, and
            // only while it runs.
            let search = format!("/secrets {}", json!({"op":"search", "origin":SITE}));
            let turn = caused(setup, setup.session, &[setup.bot], "scheduled").await[0];
            let found = finished(setup.spawn(turn, &search)).await;
            assert_eq!(found, Ok(json!({"items":[]}).to_string()));
            let context = Context {
                device: setup.other.id,
                turn,
                ..setup.context()
            };
            let other = tools::execute(&context, &setup.focus, &search).await;
            assert_eq!(other.map(|output| output.text), Err(Fault::Conflict));
            for (cancelled, lease) in [(true, HOUR), (false, -1.0)] {
                setup.update(turn, cancelled, lease).await;
                let ended = finished(setup.spawn(turn, &search)).await;
                assert_eq!(ended, Err(Fault::Conflict));
            }
            sealed(setup, 0).await;
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn old_snapshot_cannot_authorize_auto_after_unlock() {
    isolated("flow::old_snapshot_cannot_authorize_auto_after_unlock", async |setup| {
        let service = setup.browser.serve();
        let id = save(setup, "Automatic", &[setup.bot], "auto", false).await;
        let action = format!("/secrets {}", item_request(&id));
        snapshot(setup, &service, BINDING).await;
        let locked = device(setup, VAULT, Some(&json!({"op":"lock"}))).await;
        device(setup, VAULT, Some(&json!({"op":"unlock", "epoch":locked["epoch"]}))).await;
        assert_eq!(setup.execute(&action).await, Err(Fault::Conflict));
        assert!(uses(setup).await.is_empty());
        let args = json!({"bot_id":setup.bot, "origin":SITE, "binding":BINDING, "inputs":[["password",SAVED]]});
        for (error, expected) in [(Some(ONCE), "failed"), (None, "submitted")] {
            snapshot(setup, &service, BINDING).await;
            let call = setup.spawn(setup.turn, &action);
            service.submission(&args, error).await;
            let text = finished(call).await.expect("fixed status only");
            private_free(&text);
            assert_eq!(serde_json::from_str::<Value>(&text).expect("outcome"), json!({"status":expected}));
        }
        assert_eq!(uses(setup).await, [(true, "failed".to_owned()), (true, "submitted".to_owned())]);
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
async fn lock_or_rotation_before_browser_reply_prevents_saving() {
    isolated("flow::lock_or_rotation_before_browser_reply_prevents_saving", async |setup| {
        let service = setup.browser.serve();
        let args = json!({"bot_id":setup.bot, "origin":SITE, "binding":BINDING, "inputs":[["password",ONCE]]});
        for rotate in [false, true] {
            let form = Form::open(setup, &service, true, None).await;
            let mut body = form.manual(ONCE);
            body["save"] = json!(true);
            device(setup, REQUESTS, Some(&body)).await;
            // Leave the socket unanswered until the authorization transaction
            // is committed. The service may have the values; storage must not.
            wait_for_dispatch(setup, &form).await;
            let state = device(setup, VAULT, None).await;
            assert_eq!(state["protected_bots"], json!([setup.bot]));
            if rotate {
                device(setup, VAULT, Some(&json!({"op":"rotate_key", "epoch":state["epoch"]}))).await;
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
