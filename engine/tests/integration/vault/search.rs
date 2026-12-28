//! A search can narrow a bot's existing grants, never discover provider inventory.

use super::super::manage_tools::caused;
use super::*;

fn search(origin: &str, query: &str) -> String {
    format!(
        "/secrets {}",
        json!({"op":"search", "origin":origin, "query":query})
    )
}

fn metadata(text: &str) -> Value {
    private_free(text);
    serde_json::from_str(text).expect("search metadata")
}

#[tokio::test]
async fn linked_names_require_both_grants_and_never_read_the_provider() {
    isolated(
        "search::linked_names_require_both_grants_and_never_read_the_provider",
        async |setup| {
            let create = json!({"op":"save_provider", "epoch":0, "provider":{
                "id":"", "name":"Directory", "kind":"op", "node":null, "bots":[setup.bot],
                "fields":[{"id":"token", "label":"Service account token", "kind":"api_key"}]
            }, "values":{"token":TOKEN}});
            let overview = device(setup, VAULT, Some(&create)).await;
            let mut provider = overview["providers"][0].clone();
            let mut create = json!({"op":"save_item", "epoch":0, "item":{
                "id":"", "name":"Work Büro", "origin":SITE, "fields":[password()],
                "bots":[setup.bot], "approval":"ask", "expires_at":null, "provider":provider["id"]
            }, "values":{"password":REFERENCE}});
            let saved = device(setup, VAULT, Some(&create)).await;
            let expected = json!({"items":[{
                "id":saved["items"][0]["id"], "name":"Work Büro", "fields":[password()], "approval":"ask"
            }]});
            create["item"]["name"] = json!("Other Büro");
            create["item"]["bots"] = json!([]);
            device(setup, VAULT, Some(&create)).await;
            create["item"]["name"] = json!("Expired Büro");
            create["item"]["bots"] = json!([setup.bot]);
            create["item"]["expires_at"] = json!(1);
            device(setup, VAULT, Some(&create)).await;

            let all = format!("/secrets {}", json!({"op":"search", "origin":SITE}));
            let matching = search(SITE, "bÜR");
            for action in [&all, &matching] {
                assert_eq!(metadata(&setup.execute(action).await.expect("search")), expected);
            }
            for action in [
                search("https://other.example.com", "Büro"),
                search(SITE, "Directory"),
                search(SITE, "password"),
                search(SITE, "example-vault"),
            ] {
                assert_eq!(metadata(&setup.execute(&action).await.expect("no match")), json!({"items":[]}));
            }

            // The item still grants this bot, but the provider no longer does.
            provider["bots"] = json!([]);
            let revoke = json!({"op":"save_provider", "epoch":0, "provider":provider, "values":{}});
            device(setup, VAULT, Some(&revoke)).await;
            for action in [&all, &matching] {
                assert_eq!(metadata(&setup.execute(action).await.expect("revoked")), json!({"items":[]}));
            }
            device(setup, VAULT, Some(&json!({"op":"lock"}))).await;
            assert_eq!(setup.execute(&matching).await, Err(Fault::Forbidden));
        },
    )
    .await;
}

#[tokio::test]
async fn a_query_does_not_expand_private_or_scheduled_access() {
    isolated(
        "search::a_query_does_not_expand_private_or_scheduled_access",
        async |setup| {
            for (name, approval) in [("Work mail", "ask"), ("Work calendar", "auto")] {
                let save = json!({"op":"save_item", "epoch":0, "item":{
                    "id":"", "name":name, "origin":SITE, "fields":[password()],
                    "bots":[setup.bot], "approval":approval, "expires_at":null, "provider":null
                }, "values":{"password":SAVED}});
                device(setup, VAULT, Some(&save)).await;
            }
            let mail = setup
                .execute(&search(SITE, "MAIL"))
                .await
                .expect("private search");
            let found = metadata(&mail);
            assert_eq!(found["items"].as_array().expect("items").len(), 1);
            assert_eq!(found["items"][0]["name"], "Work mail");

            let action = search(SITE, "work");
            let delegated = caused(setup, setup.session, &[setup.bot], "assignment").await[0];
            assert_eq!(
                finished(setup.spawn(delegated, &action)).await,
                Err(Fault::Forbidden)
            );
            let scheduled = caused(setup, setup.session, &[setup.bot], "scheduled").await[0];
            let result = finished(setup.spawn(scheduled, &action))
                .await
                .expect("scheduled search");
            let found = metadata(&result);
            assert_eq!(found["items"].as_array().expect("items").len(), 1);
            assert_eq!(found["items"][0]["name"], "Work calendar");
            setup.store_approvals(setup.bot, &["computer"]).await;
            assert_eq!(
                finished(setup.spawn(scheduled, &action)).await,
                Err(Fault::Forbidden)
            );
        },
    )
    .await;
}
