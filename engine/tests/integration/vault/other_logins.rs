//! An unrelated or website-less Login is visible only through the paired
//! device's explicit picker. The browser still gets the original bound site.

use super::*;

#[path = "next_steps.rs"]
mod next_steps;
#[path = "proposed_account.rs"]
mod proposed_account;
#[path = "trusted_sites.rs"]
mod trusted_sites;

const OTHER: &str = "https://accounts.example.org";

fn browse_others(form: &Form) -> Value {
    json!({"action":"other_logins","id":form.id})
}

fn approve(form: &Form, id: &Value) -> Value {
    json!({"action":"submit","id":form.id,"item_id":id,"once":true,"other_site":SITE})
}

// The node projects away websites. This account is absent from the exact
// lookup and available only on the other_logins branch of the reader wire.
fn account(version: u32) -> Value {
    let mut result = listing(version);
    result["entries"][0]["username"] = json!(FIRST_USER);
    result
}

async fn exact_empty(link: &mut Node) {
    reply(
        link,
        &json!({"action":"logins","origin":SITE}),
        &json!({"entries":[]}),
        async {},
    )
    .await;
}

/// The reader wire has the search, if any, so that it can narrow the list.
fn other_sites(query: Option<&str>) -> Value {
    let mut action = json!({"action":"other_logins","origin":SITE});
    if let Some(query) = query {
        action["query"] = json!(query);
    }
    action
}

async fn others(link: &mut Node, query: Option<&str>, rows: &Value) {
    reply(link, &other_sites(query), rows, async {}).await;
}

/// Both checks around the read ask by title, whatever search found the login.
async fn resolve_other(link: &mut Node, version_after_read: u32) {
    let title = Some("Fixture Login");
    others(link, title, &account(1)).await;
    read_credentials(link, &[("password", ONCE)]).await;
    others(link, title, &account(version_after_read)).await;
}

async fn idle(service: &BrowserService, link: &mut Node) {
    tokio::select! {
        _ = link.next() => panic!("unexpected provider request"),
        () = service.idle() => {}
    }
}

#[tokio::test]
async fn only_the_paired_picker_can_release_a_live_login_to_another_site() {
    isolated("catalog::logins::other_logins::only_the_paired_picker_can_release_a_live_login_to_another_site", async |setup| {
        let service = setup.browser.serve();
        let (_, mut link, provider) = reader(setup, &[setup.bot]).await;
        let key = &setup.device.key;
        let search = format!("/secrets {}", json!({"op":"search","origin":SITE}));
        let (result, ()) = tokio::join!(setup.execute(&search), exact_empty(&mut link));
        assert_eq!(serde_json::from_str::<Value>(&result.expect("search")).expect("names"), json!({"items":[]}));
        let private = json!({"op":"other_logins","origin":SITE});
        assert_eq!(setup.execute(&format!("/secrets {private}")).await, Err(Fault::Invalid));

        direct_snapshot(setup, &service, json!({"target":"@fill:1","type":"password"})).await;
        let mut prompt = password_request();
        prompt["fields"][0]["target"] = json!("@fill:1");
        prompt["allow_save"] = json!(true);
        let ((form, card), ()) = tokio::join!(Form::pending(setup, &prompt), exact_empty(&mut link));
        assert_eq!(card["items"], json!([]));
        assert_eq!(card["direct"], true);
        let mut browse = browse_others(&form);
        denied(setup, &setup.node.key, REQUESTS, &browse).await;

        // A username beyond the first page must be found without disclosing
        // any provider locators or promoting it to an ordinary recommendation.
        let mut rows: Vec<_> = (0..256).map(|n| json!({
            "id":format!("{TEAM}/{n:026}/1"),"label":"Fixture Login"
        })).collect();
        rows.push(account(1)["entries"][0].take());
        let inventory = json!({"entries":rows});
        let (page, ()) = tokio::join!(device(setup, REQUESTS, Some(&browse)), others(&mut link, None, &inventory));
        assert_eq!(page["unavailable"], true);
        assert_eq!(page["items"].as_array().expect("limited choices").len(), 256);
        browse["query"] = json!(" FiRsT@ ");
        let (found, ()) = tokio::join!(device(setup, REQUESTS, Some(&browse)), others(&mut link, Some("FiRsT@"), &inventory));
        let id = &found["items"][0]["id"];
        assert!(id.as_str().is_some_and(|id| id.starts_with("op:") && !id.contains(LOGIN) && !id.contains(TEAM)));
        assert_eq!(found, json!({"unavailable":false,"items":[{
            "id":id,"name":"Fixture Login · first@example.test","origin":"","provider":provider["id"],
            "bots":[setup.bot],"approval":"ask","desktop":false,"expires_at":null,"fields":[password()]
        }]}));
        assert_eq!(device(setup, REQUESTS, None).await["requests"], json!([card]));

        let mut body = approve(&form, id);
        denied(setup, key, REQUESTS, &body).await; // Missing direct-fill consent.
        body["direct"] = json!(true);
        denied(setup, &setup.other.key, REQUESTS, &body).await;
        let mut missing = body.clone();
        missing.as_object_mut().expect("decision").remove("other_site");
        denied(setup, key, REQUESTS, &missing).await;
        for (field, value) in [
            ("other_site", json!(OTHER)), ("once", json!(false)), ("save", json!(true)),
            ("item_id", json!(LOGIN)), ("item_id", json!(format!("op:{TEAM}/{LOGIN}/1"))),
            ("item_id", page["items"][0]["id"].clone()),
        ] {
            let mut forged = body.clone();
            forged[field] = value;
            denied(setup, key, REQUESTS, &forged).await;
        }
        idle(&service, &mut link).await;
        let args = json!({"bot_id":setup.bot,"origin":SITE,"binding":BINDING,"inputs":[["@fill:1",ONCE]]});
        tokio::join!(device(setup, REQUESTS, Some(&body)), resolve_other(&mut link, 1), service.submission(&args, None));
        assert_outcome(setup, form.call, "filled").await;
        denied(setup, key, REQUESTS, &body).await;
        denied(setup, key, REQUESTS, &browse).await;

        // Start afresh on Auto: no learned match, no reusable device ID,
        // and the agent may not select even a genuine picker token.
        snapshot(setup, &service, BINDING).await;
        let action = format!("/secrets {}", item_request(id));
        assert_eq!(setup.execute(&action).await, Err(Fault::Invalid));
        let (post, ()) = tokio::join!(Form::request(setup, false, None), exact_empty(&mut link));
        // The names found for the first card are still known, its IDs are not.
        let mut request = browse_others(&post);
        request["query"] = browse["query"].clone();
        let new = device(setup, REQUESTS, Some(&request)).await;
        let next = &new["items"][0]["id"];
        assert_ne!(next, id);
        denied(setup, key, REQUESTS, &approve(&post, id)).await;
        let body = approve(&post, next);
        tokio::join!(post.submit(setup, &service, &body, ONCE), resolve_other(&mut link, 1));
        assert_eq!(flow::uses(setup).await, [(false, "submitted".to_owned()), (false, "submitted".to_owned())]);
        let state = device(setup, VAULT, None).await;
        assert_eq!(state["items"], json!([]));
        assert_eq!(state["providers"], json!([provider]));
        assert_eq!(state["protected_bots"], json!([setup.bot]));
        sealed(setup, 1).await;
        idle(&service, &mut link).await;
    }).await;
}

#[tokio::test]
async fn live_alternatives_recheck_revision_and_connection_grant() {
    isolated(
        "catalog::logins::other_logins::live_alternatives_recheck_revision_and_connection_grant",
        async |setup| {
            let service = setup.browser.serve();
            let (_, mut link, mut provider) = reader(setup, &[setup.bot]).await;
            let entries = account(1);
            for revoke in [false, true] {
                let (form, ()) = tokio::join!(
                    Form::open(setup, &service, false, None),
                    exact_empty(&mut link)
                );
                let browse = browse_others(&form);
                let (found, ()) = tokio::join!(
                    device(setup, REQUESTS, Some(&browse)),
                    others(&mut link, None, &entries)
                );
                let id = &found["items"][0]["id"];
                assert!(id.is_string());
                let body = approve(&form, id);
                if revoke {
                    provider["bots"] = json!([]);
                    let edit =
                        json!({"op":"save_provider","epoch":0,"provider":provider,"values":{}});
                    device(setup, VAULT, Some(&edit)).await;
                    denied(setup, &setup.device.key, REQUESTS, &body).await;
                    device(
                        setup,
                        REQUESTS,
                        Some(&json!({"action":"cancel","id":form.id})),
                    )
                    .await;
                    assert_outcome(setup, form.call, "cancelled").await;
                } else {
                    device(setup, REQUESTS, Some(&body)).await;
                    resolve_other(&mut link, 2).await;
                    assert_outcome(setup, form.call, "failed").await;
                }
            }
            assert!(flow::uses(setup).await.is_empty());
            idle(&service, &mut link).await;
        },
    )
    .await;
}

fn local(setup: &Setup, name: &str, origin: &str, value: &str) -> Value {
    json!({"op":"save_item","epoch":0,"item":{
        "id":"","name":name,"origin":origin,"fields":[password()],"bots":[setup.bot],
        "approval":"auto","expires_at":null,"provider":null
    },"values":{"password":value}})
}

#[tokio::test]
async fn choose_login_bypasses_a_sole_auto_match_but_does_not_change_grants() {
    isolated("catalog::logins::other_logins::choose_login_bypasses_a_sole_auto_match_but_does_not_change_grants", async |setup| {
        let service = setup.browser.serve();
        let key = &setup.device.key;
        let saved = device(setup, VAULT, Some(&local(setup, "Alternate", OTHER, SAVED))).await;
        let alternate = &saved["items"][0];
        let auto = device(setup, VAULT, Some(&local(setup, "Exact", SITE, ONCE))).await;
        let search = format!("/secrets {}", json!({"op":"search","origin":SITE}));
        let text = setup.execute(&search).await.expect("exact matches only");
        assert!(text.contains("Exact") && !text.contains("Alternate"));
        snapshot(setup, &service, BINDING).await;
        let mut prompt = password_request();
        prompt["choose_login"] = json!(true);
        let (form, card) = Form::pending(setup, &prompt).await;
        let [exact] = card["items"].as_array().expect("ordinary choices").as_slice() else {
            panic!("only one exact login");
        };
        assert_eq!(exact["name"], "Exact");
        let body = approve(&form, &alternate["id"]);
        denied(setup, key, REQUESTS, &body).await; // Not listed for this request yet.
        let found = device(setup, REQUESTS, Some(&browse_others(&form))).await;
        assert_eq!(found["items"][0]["origin"], OTHER);
        assert_eq!(found["items"][0]["id"], alternate["id"]);
        assert_eq!(found["items"].as_array().expect("other sites").len(), 1);
        denied(setup, key, REQUESTS, &approve(&form, &exact["id"])).await;
        let no_confirmation = json!({"action":"submit","id":form.id,"item_id":alternate["id"],"once":true});
        denied(setup, key, REQUESTS, &no_confirmation).await;
        form.submit(setup, &service, &body, SAVED).await;
        denied(setup, key, REQUESTS, &body).await;
        assert_eq!(device(setup, VAULT, None).await["items"], auto["items"]);

        // The next ordinary request still automatically uses the exact item.
        snapshot(setup, &service, BINDING).await;
        let call = setup.spawn(setup.turn, &format!("/secrets {}", password_request()));
        let args = json!({"bot_id":setup.bot,"origin":SITE,"binding":BINDING,"inputs":[["password",ONCE]]});
        service.submission(&args, None).await;
        assert_outcome(setup, call, "submitted").await;
        assert_eq!(flow::uses(setup).await, [(false,"submitted".to_owned()),(true,"submitted".to_owned())]);

        snapshot(setup, &service, BINDING).await;
        let mut pinned = item_request(&exact["id"]);
        pinned["choose_login"] = json!(true);
        assert_eq!(setup.execute(&format!("/secrets {pinned}")).await, Err(Fault::Invalid));
        let action = format!("/secrets {}", item_request(&alternate["id"]));
        assert_eq!(setup.execute(&action).await, Err(Fault::Forbidden));
        setup.store_approvals(setup.bot, &["computer"]).await;
        let pinned = Form::request(setup, false, Some(&exact["id"])).await;
        denied(setup, key, REQUESTS, &browse_others(&pinned)).await;
        denied(setup, key, REQUESTS, &approve(&pinned, &alternate["id"])).await;
        device(setup, REQUESTS, Some(&json!({"id":pinned.id,"action":"cancel"}))).await;
        assert_outcome(setup, pinned.call, "cancelled").await;
        setup.store_approvals(setup.bot, &[]).await;
        let scheduled = caused(setup, setup.session, &[setup.bot], "scheduled").await[0];
        assert_eq!(finished(setup.spawn(scheduled, &format!("/secrets {prompt}"))).await, Err(Fault::Forbidden));
        service.idle().await;
    }).await;
}

#[tokio::test]
async fn alternate_saved_items_need_compatible_fields_current_grants_and_the_listed_revision() {
    isolated("catalog::logins::other_logins::alternate_saved_items_need_compatible_fields_current_grants_and_the_listed_revision", async |setup| {
        let service = setup.browser.serve();
        let mut unassigned = local(setup, "Not granted", OTHER, SAVED);
        unassigned["item"]["approval"] = json!("ask");
        unassigned["item"]["bots"] = json!([]);
        device(setup, VAULT, Some(&unassigned)).await;
        let mut expired = local(setup, "Expired", OTHER, SAVED);
        expired["item"]["expires_at"] = json!(1);
        device(setup, VAULT, Some(&expired)).await;
        let mut incompatible = local(setup, "Different field", OTHER, SAVED);
        incompatible["item"]["fields"][0]["kind"] = json!("text");
        device(setup, VAULT, Some(&incompatible)).await;
        device(setup, VAULT, Some(&local(setup, "Granted", OTHER, SAVED))).await;
        let form = Form::open(setup, &service, false, None).await;
        let mut page = device(setup, REQUESTS, Some(&browse_others(&form))).await;
        let [item] = page["items"].as_array_mut().expect("choices").as_mut_slice() else {
            panic!("only the compatible, granted login should be visible");
        };
        assert_eq!(item["name"], "Granted");
        let body = approve(&form, &item["id"]);
        item["name"] = json!("Revised");
        let edit = json!({"op":"save_item","epoch":0,"item":item,"values":{"password":ONCE}});
        device(setup, VAULT, Some(&edit)).await;
        denied(setup, &setup.device.key, REQUESTS, &body).await;
        device(setup, REQUESTS, Some(&json!({"id":form.id,"action":"cancel"}))).await;
        assert_outcome(setup, form.call, "cancelled").await;
        assert!(flow::uses(setup).await.is_empty());
        service.idle().await;
    }).await;
}
