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

/// Answers the lookup that starts with the card.
async fn ahead(link: &mut Node, rows: &Value) {
    exact(link, rows).await;
    others(link, Some(ACCOUNT), &json!({"entries":[]})).await;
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
            // The press waits for the lookup that began with the card.
            let (found, ()) =
                tokio::join!(device(setup, REQUESTS, Some(&search)), exact(&mut link, &rows));
            assert_eq!(found["unavailable"], false);
            idle(&service, &mut link).await;
            // Pressing again asks again.
            let (again, ()) =
                tokio::join!(device(setup, REQUESTS, Some(&search)), exact(&mut link, &rows));
            assert_ne!(again["items"][0]["id"], found["items"][0]["id"]);
            let found = again;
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
            exact(&mut link, &newer).await;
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
            let theirs = owned_by(SECOND_USER);
            let mine = owned_by(ACCOUNT);
            let (found, ()) = tokio::join!(
                device(setup, REQUESTS, Some(&search)),
                ahead(&mut link, &theirs)
            );
            assert_eq!(found, json!({"items":[],"unavailable":false}));

            // A failed exact lookup leaves the answer incomplete.
            let mut broken = theirs.clone();
            broken["entries"][0]["value"] = json!(SAVED);
            let unnamed = listing(1);
            for (rows, unavailable) in [(&broken, true), (&theirs, false), (&unnamed, false)] {
                let (found, ()) = tokio::join!(device(setup, REQUESTS, Some(&search)), async {
                    exact(&mut link, rows).await;
                    others(&mut link, Some(ACCOUNT), &mine).await;
                });
                assert_eq!(found["unavailable"], unavailable);
                assert_eq!(found["items"].as_array().expect("logins").len(), 1);
                assert_eq!(found["items"][0]["origin"], "");
            }

            // Without its username, a login may be the one searched for.
            let none = json!({"entries":[]});
            for (here, elsewhere, unavailable) in [
                (&unnamed, &none, true),
                (&none, &unnamed, true),
                (&theirs, &none, false),
            ] {
                let (found, ()) = tokio::join!(device(setup, REQUESTS, Some(&search)), async {
                    exact(&mut link, here).await;
                    others(&mut link, Some(ACCOUNT), elsewhere).await;
                });
                assert_eq!(found, json!({"items":[],"unavailable":unavailable}));
            }

            let (found, ()) = tokio::join!(device(setup, REQUESTS, Some(&search)), async {
                exact(&mut link, &none).await;
                others(&mut link, Some(ACCOUNT), &mine).await;
            });
            let body = approve(&form, &found["items"][0]["id"]);
            let mut unconfirmed = body.clone();
            unconfirmed
                .as_object_mut()
                .expect("decision")
                .remove("other_site");
            denied(setup, key, REQUESTS, &unconfirmed).await;
            denied(setup, &setup.other.key, REQUESTS, &body).await;
            tokio::join!(form.submit(setup, &service, &body, ONCE), async {
                others(&mut link, Some("Fixture Login"), &mine).await;
                read_credentials(&mut link, &[("password", ONCE)]).await;
                others(&mut link, Some("Fixture Login"), &mine).await;
            });
            assert_eq!(flow::uses(setup).await, [(false, "submitted".to_owned())]);

            // Cancelling during the first lookup never starts the second.
            let (form, _) = open(setup, &service).await;
            let search = searching(&form);
            let found = device(setup, REQUESTS, Some(&search)).await;
            assert_eq!(found["items"].as_array().expect("known logins").len(), 1);
            let cancel = json!({"action":"cancel","id":form.id});
            let action = json!({"action":"logins","origin":SITE});
            tokio::join!(
                denied(setup, key, REQUESTS, &search),
                reply(&mut link, &action, &none, async {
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
            let search = searching(&form);
            let (found, ()) =
                tokio::join!(device(setup, REQUESTS, Some(&search)), exact(&mut link, &rows));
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
