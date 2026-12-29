//! Having approved an account at one step, the user isn't asked again at the
//! later steps of that sign-in. Whatever doesn't fit asks as before.

use super::*;

const ACCOUNT: &str = "alex@example.com";
const CODE: &str = "493817";

fn code(target: u8) -> Value {
    json!({"target":format!("@fill:{target}"), "type":"text", "name":"code", "role":"otp"})
}

fn named(input: &Value, name: &str) -> Value {
    let mut input = input.clone();
    input["name"] = json!(name);
    input.as_object_mut().expect("input").remove("role");
    input
}

/// The site's own logins: only the approved one, which writes it its own way.
fn rows() -> Value {
    let mut rows = listing(1);
    rows["entries"][0]["username"] = json!("Alex@Example.com");
    rows
}

/// And another one, whose username the reader may not tell.
fn beside(username: Option<&str>) -> Value {
    let mut other = json!({"id":format!("{TEAM}/{SECOND_LOGIN}/1"),"label":"Fixture Login"});
    if let Some(username) = username {
        other["username"] = json!(username);
    }
    let mut rows = rows();
    rows["entries"].as_array_mut().expect("rows").push(other);
    rows
}

async fn exact(link: &mut Node, rows: &Value) {
    reply(
        link,
        &json!({"action":"logins","origin":SITE}),
        rows,
        async {},
    )
    .await;
}

/// What the item has, with a one-time code or without.
async fn fields(link: &mut Node, with_code: bool) {
    let mut fields = json!({"entries":[{"id":"password","label":"Password","kind":"password",
        "reference":format!("op://{TEAM}/{LOGIN}/password")}]});
    if with_code {
        fields["entries"]
            .as_array_mut()
            .expect("fields")
            .push(json!({
            "id":"totp","label":"Fixture Code","kind":"otp",
            "reference":format!("op://{TEAM}/{LOGIN}/totp?attribute=otp")}));
    }
    let action = json!({"action":"fields","vault":TEAM,"item":LOGIN});
    reply(link, &action, &fields, async {}).await;
}

async fn waited_for(service: &BrowserService, direct: &[Value]) {
    login::waited(service).await;
    login::show(service, SITE, direct).await;
}

#[tokio::test]
async fn the_approved_account_signs_in_through_password_and_code_without_asking_again() {
    isolated(
        "catalog::logins::other_logins::next_steps::the_approved_account_signs_in_through_password_and_code_without_asking_again",
        async |setup| {
            let service = setup.browser.serve();
            let (_, mut link, _) = reader(setup, &[setup.bot]).await;
            // To choose first is to choose once, too.
            let prompt = json!({"op":"login","account":ACCOUNT,"choose_login":true});
            let step = [login::username(1)];
            let ((form, card), ()) = tokio::join!(
                Form::pending(setup, &prompt),
                login::show(&service, SITE, &step)
            );
            assert_eq!(card["next_steps"], true);
            names(&mut link, &on_site(&beside(None))).await;
            let other = format!("{TEAM}/{SECOND_LOGIN}/1");
            usernames(&mut link, &[(&other, Value::Null)]).await;
            let body = json!({"action":"submit","id":form.id,"values":{"username":ACCOUNT},
                "direct":true,"submits":true,"next_steps":true});
            let filled = |value: &str| {
                login::filled_in(&json!([["@fill:1", value]]), setup, true)
            };
            let args = filled(ACCOUNT);
            tokio::join!(
                device(setup, REQUESTS, Some(&body)),
                service.submitted(&args, "submitted")
            );

            // The lookup that began with the card already found the login.
            waited_for(&service, &[login::secret(1)]).await;
            let here = beside(None);
            exact(&mut link, &here).await;
            read_credentials(&mut link, &[("password", ONCE)]).await;
            exact(&mut link, &here).await;
            service.submitted(&filled(ONCE), "submitted").await;

            // The code comes from that login, though the account now has two.
            waited_for(&service, &[code(1)]).await;
            let here = beside(Some(ACCOUNT));
            exact(&mut link, &here).await;
            fields(&mut link, true).await;
            answer(
                &mut link,
                json!({"kind":"op","config":{"token":TOKEN},
                    "reference":format!("op://{TEAM}/{LOGIN}/totp?attribute=otp")}),
                CODE.as_bytes().to_vec(),
                async {
                    assert_eq!(device(setup, REQUESTS, None).await["requests"], json!([]));
                },
            )
            .await;
            exact(&mut link, &here).await;
            service.submitted(&filled(CODE), "submitted").await;
            login::waited(&service).await;
            login::show_text(&service, &format!("url: {SITE}")).await;
            assert_eq!(login::ended(form.call).await.0, "advanced");
            assert_eq!(
                flow::uses(setup).await,
                [false, true, true].map(|automatic| (automatic, "submitted".to_owned()))
            );
            let state = device(setup, VAULT, None).await;
            assert_eq!(state["trusted_sites"], json!([]));
            assert_eq!(state["items"], json!([]));
            idle(&service, &mut link).await;
        },
    )
    .await;
}

#[tokio::test]
async fn a_login_without_a_stored_code_asks_before_anything_is_sent() {
    isolated(
        "catalog::logins::other_logins::next_steps::a_login_without_a_stored_code_asks_before_anything_is_sent",
        async |setup| {
            let service = setup.browser.serve();
            let (_, mut link, _) = reader(setup, &[setup.bot]).await;
            let prompt = json!({"op":"login","account":ACCOUNT});
            let step = [login::secret(1)];
            let ((form, _), ()) = tokio::join!(
                Form::pending(setup, &prompt),
                login::show(&service, SITE, &step)
            );
            let here = rows();
            names(&mut link, &on_site(&here)).await;
            let mut search = browse_others(&form);
            search["query"] = json!(ACCOUNT);
            let found = device(setup, REQUESTS, Some(&search)).await;
            let body = json!({"action":"submit","id":form.id,"item_id":found["items"][0]["id"],
                "once":true,"direct":true,"submits":true,"next_steps":true});
            let filled = |value: &str| {
                login::filled_in(&json!([["@fill:1", value]]), setup, true)
            };
            let args = filled(ONCE);
            tokio::join!(
                device(setup, REQUESTS, Some(&body)),
                service.submitted(&args, "submitted"),
                async {
                    exact(&mut link, &here).await;
                    read_credentials(&mut link, &[("password", ONCE)]).await;
                    exact(&mut link, &here).await;
                }
            );

            waited_for(&service, &[code(1)]).await;
            exact(&mut link, &here).await;
            fields(&mut link, false).await;
            let card = asked(setup).await;
            assert_eq!(card["fields"][0]["kind"], "otp");
            assert_eq!(card["account"], ACCOUNT);
            assert!(card.get("next_steps").is_none(), "nothing follows a code");
            assert_eq!(flow::uses(setup).await.len(), 1);
            let mut typed = json!({"action":"submit","id":card["id"],"values":{"otp":CODE},
                "direct":true,"submits":true});
            typed["next_steps"] = json!(true);
            denied(setup, &setup.device.key, REQUESTS, &typed).await;
            typed.as_object_mut().expect("decision").remove("next_steps");
            let args = filled(CODE);
            tokio::join!(
                device(setup, REQUESTS, Some(&typed)),
                service.submitted(&args, "submitted")
            );
            login::waited(&service).await;
            login::show_text(&service, &format!("url: {SITE}")).await;
            assert_eq!(login::ended(form.call).await.0, "advanced");
            assert_eq!(
                flow::uses(setup).await,
                [false, false].map(|automatic| (automatic, "submitted".to_owned()))
            );
            idle(&service, &mut link).await;
        },
    )
    .await;
}

async fn asked(setup: &Setup) -> Value {
    tokio::time::timeout(WAIT, async {
        loop {
            let mut open = device(setup, REQUESTS, None).await;
            if let Some(card) = open["requests"].as_array_mut().expect("requests").pop() {
                return card;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the user is asked")
}

/// A request for the one direct input of a fresh snapshot, named as in the
/// saved item, with a proposed account so that it asks unless approved.
async fn prompt(setup: &Setup, service: &BrowserService, id: &str) -> Value {
    let input = match id {
        "login" => named(&login::username(1), id),
        _ => named(&login::secret(1), id),
    };
    direct_snapshot(setup, service, input).await;
    let kind = if id == "login" { "text" } else { "password" };
    json!({"op":"request","title":"Sign in","origin":SITE,"account":ACCOUNT,
        "fields":[{"id":id,"kind":kind,"label":"Sign in","target":"@fill:1"}]})
}

fn choosing(form: &Form, item: &Value) -> Value {
    json!({"action":"submit","id":form.id,"item_id":item,"once":true,"direct":true,
        "next_steps":true})
}

/// The username step with the saved login, approved by the device of `key`.
async fn approve_username(
    setup: &Setup,
    service: &BrowserService,
    key: &str,
    item: &Value,
    next_steps: bool,
) {
    let prompt = prompt(setup, service, "login").await;
    let (form, card) = Form::pending(setup, &prompt).await;
    assert_eq!(card["next_steps"], true);
    let mut body = choosing(&form, item);
    if !next_steps {
        body.as_object_mut().expect("decision").remove("next_steps");
    }
    let args = login::filled_in(&json!([["@fill:1", "example"]]), setup, false);
    let (response, ()) = tokio::join!(
        request(setup, Some(key), REQUESTS, Some(&body)),
        service.submission(&args, None)
    );
    assert_eq!(response.status, 200);
    assert_outcome(setup, form.call, "filled").await;
}

async fn cancel(setup: &Setup, form: Form) {
    let cancel = json!({"action":"cancel","id":form.id});
    device(setup, REQUESTS, Some(&cancel)).await;
    assert_outcome(setup, form.call, "cancelled").await;
}

#[tokio::test]
async fn an_approval_that_was_not_given_or_has_ended_asks_again() {
    isolated(
        "catalog::logins::other_logins::next_steps::an_approval_that_was_not_given_or_has_ended_asks_again",
        async |setup| {
            let service = setup.browser.serve();
            let item = flow::save(setup, "Work", &[setup.bot], "auto", true).await;
            let key = &setup.device.key;
            let password = login::filled_in(&json!([["@fill:1", SAVED]]), setup, false);

            approve_username(setup, &service, key, &item, true).await;
            let next = prompt(setup, &service, "password").await;
            let call = setup.spawn(setup.turn, &format!("/secrets {next}"));
            service.submission(&password, None).await;
            assert_outcome(setup, call, "filled").await;
            let uses = |count: usize| {
                let mut uses = vec![(false, "submitted".to_owned()); count];
                uses[1].0 = true;
                uses
            };
            assert_eq!(flow::uses(setup).await, uses(2));
            // Each kind of field only once.
            let again = prompt(setup, &service, "password").await;
            let (form, _) = Form::pending(setup, &again).await;
            cancel(setup, form).await;

            for (index, end) in [
                "not given", "choose", "manual", "cancelled", "locked", "edited", "revoked",
            ]
            .into_iter()
            .enumerate()
            {
                let approver = if end == "revoked" { &setup.other.key } else { key };
                let items = device(setup, VAULT, None).await["items"].take();
                let item = &items[0]["id"];
                approve_username(setup, &service, approver, item, end != "not given").await;
                match end {
                    "cancelled" => {
                        let again = prompt(setup, &service, "login").await;
                        let (form, _) = Form::pending(setup, &again).await;
                        cancel(setup, form).await;
                    }
                    "locked" => {
                        let locked = device(setup, VAULT, Some(&json!({"op":"lock"}))).await;
                        let unlock = json!({"op":"unlock","epoch":locked["epoch"]});
                        device(setup, VAULT, Some(&unlock)).await;
                    }
                    "edited" => {
                        let epoch = device(setup, VAULT, None).await["epoch"].take();
                        let mut item = items[0].clone();
                        item["name"] = json!("Changed");
                        let edit = json!({"op":"save_item","epoch":epoch,"item":item,"values":{}});
                        device(setup, VAULT, Some(&edit)).await;
                    }
                    "revoked" => Auth::new(setup.pool().clone())
                        .revoke(setup.other.id)
                        .await
                        .expect("revoke the approving device"),
                    _ => {}
                }
                let mut next = prompt(setup, &service, "password").await;
                if end == "choose" {
                    next["choose_login"] = json!(true);
                }
                if end == "manual" {
                    setup.store_approvals(setup.bot, &["computer"]).await;
                }
                let (form, card) = Form::pending(setup, &next).await;
                assert_eq!(card.get("next_steps").is_none(), end == "manual", "{end}");
                cancel(setup, form).await;
                if end == "manual" {
                    setup.store_approvals(setup.bot, &[]).await;
                }
                assert_eq!(flow::uses(setup).await, uses(3 + index), "{end}");
            }
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn only_an_offered_choice_that_needs_no_further_consent_counts_for_later() {
    isolated(
        "catalog::logins::other_logins::next_steps::only_an_offered_choice_that_needs_no_further_consent_counts_for_later",
        async |setup| {
            let service = setup.browser.serve();
            let key = &setup.device.key;
            let asks = flow::save(setup, "Asks", &[setup.bot], "ask", true).await;
            let elsewhere = device(setup, VAULT, Some(&local(setup, "Other", OTHER, SAVED))).await;
            let elsewhere = &elsewhere["items"][1]["id"];

            let step = prompt(setup, &service, "password").await;
            let (form, card) = Form::pending(setup, &step).await;
            assert_eq!(card["next_steps"], true);
            let found = device(setup, REQUESTS, Some(&browse_others(&form))).await;
            assert_eq!(&found["items"][0]["id"], elsewhere);
            let typed = json!({"action":"submit","id":form.id,"values":{"password":ACCOUNT},
                "direct":true,"next_steps":true});
            let mut other = choosing(&form, elsewhere);
            other["other_site"] = json!(SITE);
            let mut no = choosing(&form, &asks);
            no["next_steps"] = json!(false);
            for body in [&typed, &choosing(&form, &asks), &other, &no] {
                denied(setup, key, REQUESTS, body).await;
            }
            // Each of them is still fine for this one step.
            other.as_object_mut().expect("decision").remove("next_steps");
            let args = login::filled_in(&json!([["@fill:1", SAVED]]), setup, false);
            tokio::join!(
                device(setup, REQUESTS, Some(&other)),
                service.submission(&args, None)
            );
            assert_outcome(setup, form.call, "filled").await;

            // Not for a separate request that fills nothing on the page.
            snapshot(setup, &service, BINDING).await;
            let mut post = password_request();
            post["account"] = json!(ACCOUNT);
            let (form, card) = Form::pending(setup, &post).await;
            assert!(card.get("next_steps").is_none());
            let mut body = choosing(&form, &asks);
            body.as_object_mut().expect("decision").remove("direct");
            denied(setup, key, REQUESTS, &body).await;
            cancel(setup, form).await;
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn trust_given_with_an_approval_is_kept_but_the_approval_serves_the_next_step() {
    isolated(
        "catalog::logins::other_logins::next_steps::trust_given_with_an_approval_is_kept_but_the_approval_serves_the_next_step",
        async |setup| {
            let service = setup.browser.serve();
            let (_, mut link, _) = reader(setup, &[setup.bot]).await;
            // The registry of trusted sites keeps this name.
            let mut portal = rows();
            portal["entries"][0]["label"] = json!("Team Portal");
            let prompt = json!({"op":"login"});
            let step = [login::username(1)];
            let ((form, _), (), ()) = tokio::join!(
                Form::pending(setup, &prompt),
                login::show(&service, SITE, &step),
                exact_empty(&mut link)
            );
            let search = browse_others(&form);
            let (found, ()) = tokio::join!(
                device(setup, REQUESTS, Some(&search)),
                names(&mut link, &portal)
            );
            let mut body = approve(&form, &found["items"][0]["id"]);
            for field in ["direct", "submits", "trust_site", "next_steps"] {
                body[field] = json!(true);
            }
            let title = Some("Team Portal");
            for (field, value) in [("username", "example"), ("password", ONCE)] {
                if field == "username" {
                    device(setup, REQUESTS, Some(&body)).await;
                } else {
                    waited_for(&service, &[login::secret(1)]).await;
                }
                // Trust alone would look for the site's own logins first.
                others(&mut link, title, &portal).await;
                read_credentials(&mut link, &[(field, value)]).await;
                others(&mut link, title, &portal).await;
                let args = login::filled_in(&json!([["@fill:1", value]]), setup, true);
                service.submitted(&args, "submitted").await;
            }
            login::waited(&service).await;
            login::show_text(&service, &format!("url: {SITE}")).await;
            assert_eq!(login::ended(form.call).await.0, "advanced");
            assert_eq!(
                flow::uses(setup).await,
                [false, true].map(|automatic| (automatic, "submitted".to_owned()))
            );
            let sites = device(setup, VAULT, None).await["trusted_sites"].take();
            assert_eq!(sites.as_array().expect("sites").len(), 1);
            assert_eq!(sites[0]["origin"], SITE);
            idle(&service, &mut link).await;
        },
    )
    .await;
}
