//! The bot may propose the account to sign in with. Unless the user trusts it
//! for the site, the card opens before any password manager has answered.
//! What is looked up meanwhile shows only in the user's own search.

use super::*;

const ACCOUNT: &str = "alex@example.com";

fn proposing() -> Value {
    let mut prompt = password_request();
    prompt["account"] = json!(ACCOUNT);
    prompt
}

fn searching(form: &Form) -> Value {
    let mut body = browse_others(form);
    body["query"] = json!(ACCOUNT);
    body
}

/// The fixture login as the reader names it with this username.
fn owned_by(username: &str) -> Value {
    let mut rows = listing(1);
    rows["entries"][0]["username"] = json!(username);
    rows
}

async fn exact(link: &mut Node, rows: &Value) {
    let action = json!({"action":"logins","origin":SITE});
    reply(link, &action, rows, async {}).await;
}

async fn open(setup: &Setup, service: &BrowserService) -> (Form, Value) {
    snapshot(setup, service, BINDING).await;
    let (form, card) = Form::pending(setup, &proposing()).await;
    assert_eq!(card["account"], ACCOUNT);
    assert!(card.get("live_logins_unavailable").is_none());
    (form, card)
}

#[tokio::test]
async fn the_card_opens_without_a_reader_and_uses_an_exact_login_the_device_listed() {
    isolated(
        "catalog::logins::other_logins::proposed_account::the_card_opens_without_a_reader_and_uses_an_exact_login_the_device_listed",
        async |setup| {
            let service = setup.browser.serve();
            let (_, mut link, _) = reader(setup, &[setup.bot]).await;
            let key = &setup.device.key;
            // Without the proposal, Auto would submit this only exact match.
            device(setup, VAULT, Some(&local(setup, "Exact", SITE, SAVED))).await;
            let (form, card) = open(setup, &service).await;
            let [saved] = card["items"].as_array().expect("saved logins").as_slice() else {
                panic!("only the saved exact login");
            };
            assert_eq!(saved["name"], "Exact");

            // The whole site is listed, and only the proposed account shown.
            let mut rows = owned_by(ACCOUNT);
            rows["entries"].as_array_mut().expect("rows").push(json!({
                "id":format!("{TEAM}/{SECOND_LOGIN}/1"),"label":"Fixture Login","username":SECOND_USER
            }));
            let search = searching(&form);
            let all = on_site(&rows);
            // The press waits for the lookup that began with the card.
            let (found, ()) =
                tokio::join!(device(setup, REQUESTS, Some(&search)), names(&mut link, &all));
            assert_eq!(found["unavailable"], false);
            assert!(found.get("loading").is_none());
            idle(&service, &mut link).await;
            // Pressing again asks again. What is still there stays the same.
            let (again, ()) =
                tokio::join!(device(setup, REQUESTS, Some(&search)), names(&mut link, &all));
            assert_eq!(again, found);
            let [login] = found["items"].as_array().expect("logins").as_slice() else {
                panic!("only the proposed account");
            };
            assert_eq!(login["name"], format!("Fixture Login · {ACCOUNT}"));
            assert_eq!(login["origin"], SITE);
            // Polling never carries the list, and other sites weren't asked.
            assert_eq!(device(setup, REQUESTS, None).await["requests"], json!([card]));
            idle(&service, &mut link).await;

            let body = json!({"action":"submit","id":form.id,"item_id":login["id"],"once":true});
            denied(setup, &setup.other.key, REQUESTS, &body).await;
            for (field, value) in [
                ("other_site", json!(SITE)),
                ("trust_site", json!(true)),
                ("once", json!(false)),
                ("save", json!(true)),
                ("values", json!({"password":ONCE})),
                ("item_id", json!(format!("op:{TEAM}/{LOGIN}/1"))),
            ] {
                let mut forged = body.clone();
                forged[field] = value;
                denied(setup, key, REQUESTS, &forged).await;
            }
            let mut trusting = approve(&form, &login["id"]);
            trusting["trust_site"] = json!(true);
            denied(setup, key, REQUESTS, &trusting).await;
            idle(&service, &mut link).await;

            // The reader has no time for the username when it is asked again.
            tokio::join!(form.submit(setup, &service, &body, ONCE), async {
                exact(&mut link, &rows).await;
                read_credentials(&mut link, &[("password", ONCE)]).await;
                exact(&mut link, &listing(1)).await;
            });
            assert_eq!(flow::uses(setup).await, [(false, "submitted".to_owned())]);
            denied(setup, key, REQUESTS, &body).await;

            // A known name can be out of date, but is then never filled.
            let (form, _) = open(setup, &service).await;
            let search = searching(&form);
            let found = device(setup, REQUESTS, Some(&search)).await;
            idle(&service, &mut link).await;
            let body = json!({"action":"submit","id":form.id,
                "item_id":found["items"][0]["id"],"once":true});
            let mut newer = rows.clone();
            newer["entries"][0]["id"] = json!(format!("{TEAM}/{LOGIN}/2"));
            device(setup, REQUESTS, Some(&body)).await;
            exact(&mut link, &newer).await;
            assert_outcome(setup, form.call, "failed").await;
            assert_eq!(flow::uses(setup).await.len(), 1);
            // Nor is it known any longer.
            let (form, _) = open(setup, &service).await;
            names(&mut link, &on_site(&newer)).await;
            let cancel = json!({"action":"cancel","id":form.id});
            device(setup, REQUESTS, Some(&cancel)).await;
            assert_outcome(setup, form.call, "cancelled").await;
            idle(&service, &mut link).await;
        },
    )
    .await;
}

#[tokio::test]
async fn other_sites_follow_only_without_an_exact_login_and_still_need_confirmation() {
    isolated(
        "catalog::logins::other_logins::proposed_account::other_sites_follow_only_without_an_exact_login_and_still_need_confirmation",
        async |setup| {
            let service = setup.browser.serve();
            let (_, mut link, _) = reader(setup, &[setup.bot]).await;
            let key = &setup.device.key;
            let (form, card) = open(setup, &service).await;
            assert_eq!(card["items"], json!([]));
            let search = searching(&form);
            // A login of this site and one of another, with their usernames.
            let second = format!("{TEAM}/{SECOND_LOGIN}");
            let list = |version: u8, here: Option<&str>, there: Option<&str>| {
                let row = |id: String, username: Option<&str>| {
                    let mut row = json!({"id":id,"label":"Fixture Login"});
                    if let Some(username) = username {
                        row["username"] = json!(username);
                    }
                    row
                };
                let mut here = row(format!("{second}/{version}"), here);
                here["sites"] = json!([SITE]);
                json!({"entries":[here, row(format!("{TEAM}/{LOGIN}/1"), there)]})
            };
            let theirs = list(1, Some(SECOND_USER), Some("someone@example.test"));
            let (found, ()) = tokio::join!(
                device(setup, REQUESTS, Some(&search)),
                names(&mut link, &theirs)
            );
            assert_eq!(found, json!({"items":[],"unavailable":false}));

            // A login that can't be read may be the one searched for. One
            // without a username isn't, and neither costs others anything.
            for (version, told, mine, unavailable) in [
                (2, false, false, true),
                (3, true, false, false),
                (4, false, true, false),
            ] {
                let there = if mine { ACCOUNT } else { "someone@example.test" };
                let (found, ()) = tokio::join!(device(setup, REQUESTS, Some(&search)), async {
                    names(&mut link, &list(version, None, Some(there))).await;
                    let id = format!("{second}/{version}");
                    if told {
                        usernames(&mut link, &[(&id, Value::Null)]).await;
                    } else {
                        let action = json!({"action":"usernames","logins":[id]});
                        reply(&mut link, &action, &json!({}), async {}).await;
                    }
                });
                assert_eq!(found["unavailable"], unavailable, "{version}");
                assert!(found.get("loading").is_none());
                let items = found["items"].as_array().expect("logins");
                assert_eq!(items.len(), usize::from(mine));
                assert!(items.iter().all(|item| item["origin"] == ""));
            }

            let mine = list(5, Some(SECOND_USER), Some(ACCOUNT));
            let (found, ()) = tokio::join!(
                device(setup, REQUESTS, Some(&search)),
                names(&mut link, &mine)
            );
            let body = approve(&form, &found["items"][0]["id"]);
            let mut unconfirmed = body.clone();
            unconfirmed
                .as_object_mut()
                .expect("decision")
                .remove("other_site");
            denied(setup, key, REQUESTS, &unconfirmed).await;
            denied(setup, &setup.other.key, REQUESTS, &body).await;
            let mine = owned_by(ACCOUNT);
            tokio::join!(form.submit(setup, &service, &body, ONCE), async {
                others(&mut link, Some("Fixture Login"), &mine).await;
                read_credentials(&mut link, &[("password", ONCE)]).await;
                others(&mut link, Some("Fixture Login"), &mine).await;
            });
            assert_eq!(flow::uses(setup).await, [(false, "submitted".to_owned())]);

            // Cancelling ends the wait of the form, not the lookup it shares.
            let (form, _) = open(setup, &service).await;
            let search = searching(&form);
            let cancel = json!({"action":"cancel","id":form.id});
            let action = json!({"action":"all_logins"});
            let list = list(5, Some(SECOND_USER), Some(ACCOUNT));
            tokio::join!(
                denied(setup, key, REQUESTS, &search),
                reply(&mut link, &action, &list, async {
                    device(setup, REQUESTS, Some(&cancel)).await;
                })
            );
            assert_outcome(setup, form.call, "cancelled").await;
            idle(&service, &mut link).await;
        },
    )
    .await;
}

#[tokio::test]
async fn a_reader_that_keeps_failing_leaves_the_form_usable() {
    isolated(
        "catalog::logins::other_logins::proposed_account::a_reader_that_keeps_failing_leaves_the_form_usable",
        async |setup| {
            let service = setup.browser.serve();
            let (_, mut link, _) = reader(setup, &[setup.bot]).await;
            let (form, _) = open(setup, &service).await;
            let search = searching(&form);
            let (action, broken) = (json!({"action":"all_logins"}), json!({}));
            let (found, ()) = tokio::join!(
                device(setup, REQUESTS, Some(&search)),
                reply(&mut link, &action, &broken, async {})
            );
            let failed = json!({"items":[],"unavailable":true});
            assert_eq!(found, failed);
            // Searching again is allowed, and doesn't start the reader each time.
            for _ in 0..3 {
                assert_eq!(device(setup, REQUESTS, Some(&search)).await, failed);
            }
            idle(&service, &mut link).await;
            let body = form.manual(ONCE);
            form.submit(setup, &service, &body, ONCE).await;
            assert_eq!(flow::uses(setup).await, [(false, "submitted".to_owned())]);
        },
    )
    .await;
}

#[tokio::test]
async fn an_invalid_or_scheduled_proposal_is_refused_before_any_lookup() {
    isolated(
        "catalog::logins::other_logins::proposed_account::an_invalid_or_scheduled_proposal_is_refused_before_any_lookup",
        async |setup| {
            let service = setup.browser.serve();
            let (_, mut link, _) = reader(setup, &[setup.bot]).await;
            let saved = device(setup, VAULT, Some(&local(setup, "Exact", SITE, SAVED))).await;
            snapshot(setup, &service, BINDING).await;
            for account in [
                Value::Null,
                json!(""),
                json!("  "),
                json!("alex\n@example.com"),
                json!("a".repeat(201)),
                json!("Bearer abcdef1234567890"),
            ] {
                let mut prompt = proposing();
                prompt["account"] = account;
                assert_eq!(
                    setup.execute(&format!("/secrets {prompt}")).await,
                    Err(Fault::Invalid)
                );
            }
            let mut pinned = proposing();
            pinned["item_id"] = saved["items"][0]["id"].clone();
            assert_eq!(
                setup.execute(&format!("/secrets {pinned}")).await,
                Err(Fault::Invalid)
            );
            let turn = caused(setup, setup.session, &[setup.bot], "scheduled").await[0];
            let scheduled = setup.spawn(turn, &format!("/secrets {}", proposing()));
            assert_eq!(finished(scheduled).await, Err(Fault::Forbidden));
            assert_eq!(device(setup, REQUESTS, None).await["requests"], json!([]));
            assert!(flow::uses(setup).await.is_empty());
            idle(&service, &mut link).await;
        },
    )
    .await;
}

/// `login` hands the proposal on, and submits what the user found there.
#[tokio::test]
async fn a_sign_in_submits_the_login_the_user_found_on_the_card() {
    isolated(
        "catalog::logins::other_logins::proposed_account::a_sign_in_submits_the_login_the_user_found_on_the_card",
        async |setup| {
            let service = setup.browser.serve();
            let (_, mut link, _) = reader(setup, &[setup.bot]).await;
            let prompt = json!({"op":"login","account":ACCOUNT});
            let fields = [login::secret(1)];
            let ((form, card), ()) = tokio::join!(
                Form::pending(setup, &prompt),
                login::show(&service, SITE, &fields)
            );
            assert_eq!(card["account"], ACCOUNT);
            assert_eq!(card["submits"], true);
            let rows = owned_by(ACCOUNT);
            let all = on_site(&rows);
            let search = searching(&form);
            let (found, ()) =
                tokio::join!(device(setup, REQUESTS, Some(&search)), names(&mut link, &all));
            let body = json!({"action":"submit","id":form.id,"item_id":found["items"][0]["id"],
                "once":true,"direct":true,"submits":true});
            let args = login::filled_in(&json!([["@fill:1", ONCE]]), setup, true);
            tokio::join!(
                device(setup, REQUESTS, Some(&body)),
                service.submitted(&args, "submitted"),
                async {
                    exact(&mut link, &rows).await;
                    read_credentials(&mut link, &[("password", ONCE)]).await;
                    exact(&mut link, &rows).await;
                }
            );
            login::waited(&service).await;
            login::show_text(&service, &format!("url: {SITE}")).await;
            assert_eq!(login::ended(form.call).await.0, "advanced");
            assert_eq!(flow::uses(setup).await, [(false, "submitted".to_owned())]);
            idle(&service, &mut link).await;
        },
    )
    .await;
}
