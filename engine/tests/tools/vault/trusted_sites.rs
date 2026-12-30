//! Separate consent lets one reviewed login be used again at one origin.
//! Anything other than that exact login and grant goes back to the user.

use super::*;

// The registry keeps the shown name. Avoid the fixture's private metadata so
// every other provider detail is still checked against the whole database.
const TITLE: &str = "Team Portal";
const PORTAL: &str = "Team Portal · alex@example.com";
const OTHER_PORT: &str = "https://signin.example.com:8443";

/// The account is never alone: an unrelated login must not block its reuse.
fn portal(version: u32) -> Value {
    json!({"entries":[
        {"id":format!("{TEAM}/{SECOND_LOGIN}/9"),"label":"Unrelated","username":SECOND_USER},
        {"id":format!("{TEAM}/{LOGIN}/{version}"),"label":TITLE,"username":"alex@example.com"}
    ]})
}

fn trusting(form: &Form, id: &Value) -> Value {
    let mut body = approve(form, id);
    body["trust_site"] = json!(true);
    body
}

fn choosing() -> Value {
    let mut prompt = password_request();
    prompt["choose_login"] = json!(true);
    prompt
}

fn inputs(setup: &Setup, value: &str) -> Value {
    json!({"bot_id":setup.bot,"origin":SITE,"binding":BINDING,"inputs":[["password",value]]})
}

fn named<'a>(rows: &'a Value, name: &str) -> &'a Value {
    let mut found = rows
        .as_array()
        .expect("rows")
        .iter()
        .filter(|row| row["name"] == name);
    let row = found.next().expect("named row");
    assert!(found.next().is_none(), "{name} listed twice");
    row
}

async fn trusted(setup: &Setup) -> Value {
    device(setup, VAULT, None).await["trusted_sites"].take()
}

fn revocation(site: &Value) -> Value {
    json!({"op":"revoke_trusted_site","id":site["id"]})
}

async fn revoke(setup: &Setup, site: &Value) -> Value {
    device(setup, VAULT, Some(&revocation(site))).await["trusted_sites"].take()
}

/// Takes a fresh snapshot and makes a request that must ask the user, who
/// cancels it. Answers the card.
async fn asks(
    setup: &Setup,
    service: &BrowserService,
    context: &Context<'_>,
    focus: &Focus,
    prompt: &Value,
) -> Value {
    let origin = prompt["origin"].as_str().expect("site");
    let header = json!({"binding":BINDING,"origin":origin,
        "targets":[{"form":0,"target":"password","type":"password"}]});
    let page = format!("Croffle-private-form/1 {header}\nurl: {origin}/");
    let (shown, ()) = tokio::join!(
        tools::execute(context, focus, r#"/browser {"type":"snapshot"}"#),
        async { service.next().await.answer(&page, false, &[]).await }
    );
    assert!(
        shown
            .expect("browser snapshot")
            .text
            .contains("Secure form targets: ")
    );

    let action = format!("/secrets {prompt}");
    let cancel = async {
        let card = tokio::time::timeout(WAIT, async {
            loop {
                let mut open = device(setup, REQUESTS, None).await;
                if let Some(card) = open["requests"].as_array_mut().expect("requests").pop() {
                    return card;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("the user is asked");
        assert_eq!(card["bot"], context.bot);
        assert_eq!(card["origin"], origin);
        let body = json!({"action":"cancel","id":card["id"]});
        device(setup, REQUESTS, Some(&body)).await;
        card
    };
    let (result, card) = tokio::join!(tools::execute(context, focus, &action), cancel);
    assert_eq!(
        serde_json::from_str::<Value>(&result.expect("reviewed request").text).expect("outcome"),
        json!({"status":"cancelled"})
    );
    card
}

async fn asks_here(setup: &Setup, service: &BrowserService, prompt: &Value) -> Value {
    asks(setup, service, &setup.context(), &setup.focus, prompt).await
}

/// Opens the other logins of a pending form and answers the portal's ID.
async fn pick(setup: &Setup, form: &Form, link: &mut Node) -> Value {
    let (browse, rows) = (browse_others(form), portal(1));
    let (found, ()) = tokio::join!(device(setup, REQUESTS, Some(&browse)), names(link, &rows));
    named(&found["items"], PORTAL)["id"].clone()
}

async fn read_portal(link: &mut Node, after: &Value, before_reply: impl Future<Output = ()>) {
    others(link, Some(TITLE), &portal(1)).await;
    read_credentials(link, &[("password", ONCE)]).await;
    reply(link, &other_sites(Some(TITLE)), after, before_reply).await;
}

/// Approves the portal once. Nothing may be trusted yet.
async fn use_portal(setup: &Setup, service: &BrowserService, link: &mut Node, trust: bool) {
    let (form, ()) = tokio::join!(Form::open(setup, service, false, None), exact_empty(link));
    let id = pick(setup, &form, link).await;
    approve_portal(setup, service, link, form, &id, trust).await;
}

async fn approve_portal(
    setup: &Setup,
    service: &BrowserService,
    link: &mut Node,
    form: Form,
    id: &Value,
    trust: bool,
) {
    let body = if trust {
        trusting(&form, id)
    } else {
        approve(&form, id)
    };
    let rows = portal(1);
    tokio::join!(
        form.submit(setup, service, &body, ONCE),
        read_portal(link, &rows, async {})
    );
}

/// An ordinary request that goes for the trusted portal without asking.
async fn reuse_portal(
    setup: &Setup,
    service: &BrowserService,
    link: &mut Node,
    prompt: &Value,
    before_dispatch: impl Future<Output = ()>,
) -> JoinHandle<Result<String, Fault>> {
    snapshot(setup, service, BINDING).await;
    let call = setup.spawn(setup.turn, &format!("/secrets {prompt}"));
    exact_empty(link).await;
    // The record already names the login, so don't load the whole account.
    others(link, Some(PORTAL), &portal(1)).await;
    read_portal(link, &portal(1), before_dispatch).await;
    call
}

async fn reuse_saved(setup: &Setup, service: &BrowserService, expected: &str) {
    snapshot(setup, service, BINDING).await;
    let call = setup.spawn(setup.turn, &format!("/secrets {}", password_request()));
    service.submission(&inputs(setup, expected), None).await;
    assert_outcome(setup, call, "submitted").await;
    assert_eq!(
        flow::uses(setup).await.last(),
        Some(&(true, "submitted".to_owned()))
    );
}

/// Trusts the saved item `name` for the site through the forced picker.
async fn trust_saved(setup: &Setup, service: &BrowserService, name: &str, value: &str) {
    snapshot(setup, service, BINDING).await;
    let (form, _) = Form::pending(setup, &choosing()).await;
    let found = device(setup, REQUESTS, Some(&browse_others(&form))).await;
    let body = trusting(&form, &named(&found["items"], name)["id"]);
    form.submit(setup, service, &body, value).await;
}

async fn save(setup: &Setup, body: &Value, name: &str) -> Value {
    let state = device(setup, VAULT, Some(body)).await;
    named(&state["items"], name).clone()
}

#[tokio::test]
async fn live_trust_needs_valid_separate_consent_and_a_dispatch() {
    isolated(
        "catalog::logins::other_logins::trusted_sites::live_trust_needs_valid_separate_consent_and_a_dispatch",
        async |setup| {
            let service = setup.browser.serve();
            let (_, mut link, _) = reader(setup, &[setup.bot]).await;
            let key = &setup.device.key;
            assert_eq!(trusted(setup).await, json!([]));

            let (form, ()) = tokio::join!(
                Form::open(setup, &service, false, None),
                exact_empty(&mut link)
            );
            let id = pick(setup, &form, &mut link).await;
            let body = trusting(&form, &id);
            for (field, value) in [
                ("trust_site", json!("yes")),
                ("other_site", json!(OTHER)),
                ("other_site", Value::Null),
                ("once", json!(false)),
                ("save", json!(true)),
                ("item_id", json!(format!("op:{TEAM}/{LOGIN}/1"))),
            ] {
                let mut forged = body.clone();
                forged[field] = value;
                denied(setup, key, REQUESTS, &forged).await;
            }
            let mut manual = form.manual(ONCE);
            manual["trust_site"] = json!(true);
            denied(setup, key, REQUESTS, &manual).await;
            let cancel = json!({"action":"cancel","id":form.id,"trust_site":true});
            denied(setup, key, REQUESTS, &cancel).await;
            // Another paired device never saw this list.
            denied(setup, &setup.other.key, REQUESTS, &body).await;
            idle(&service, &mut link).await;
            assert_eq!(trusted(setup).await, json!([]));

            // The login changes while it is read, so nothing is dispatched.
            device(setup, REQUESTS, Some(&body)).await;
            read_portal(&mut link, &portal(2), async {}).await;
            assert_outcome(setup, form.call, "failed").await;
            assert!(flow::uses(setup).await.is_empty());
            assert_eq!(trusted(setup).await, json!([]));

            // Without the extra consent one use stays one use.
            use_portal(setup, &service, &mut link, false).await;
            assert_eq!(trusted(setup).await, json!([]));
            // The next card still knows the names, so the reader isn't asked.
            let (form, ()) = tokio::join!(
                Form::open(setup, &service, false, None),
                exact_empty(&mut link)
            );
            let found = device(setup, REQUESTS, Some(&browse_others(&form))).await;
            let id = named(&found["items"], PORTAL)["id"].clone();
            approve_portal(setup, &service, &mut link, form, &id, true).await;
            let sites = trusted(setup).await;
            assert_eq!(
                sites,
                json!([{"id":sites[0]["id"],"bot":setup.bot,"origin":SITE,
                    "name":PORTAL,"source":"1Password"}])
            );
            assert!(sites[0]["id"].as_str().is_some_and(|id| !id.is_empty()));
            let state = device(setup, VAULT, None).await;
            assert_eq!(state["items"], json!([]));
            sealed(setup, 1).await;
            idle(&service, &mut link).await;
        },
    )
    .await;
}

#[tokio::test]
async fn a_trusted_live_login_is_reused_unless_access_changes_before_dispatch() {
    isolated(
        "catalog::logins::other_logins::trusted_sites::a_trusted_live_login_is_reused_unless_access_changes_before_dispatch",
        async |setup| {
            let service = setup.browser.serve();
            let (_, mut link, _) = reader(setup, &[setup.bot]).await;
            use_portal(setup, &service, &mut link, true).await;
            let sites = trusted(setup).await;
            let prompt = password_request();

            let call = reuse_portal(setup, &service, &mut link, &prompt, async {
                assert_eq!(device(setup, REQUESTS, None).await["requests"], json!([]));
            })
            .await;
            service.submission(&inputs(setup, ONCE), None).await;
            assert_outcome(setup, call, "submitted").await;
            let uses = [
                (false, "submitted".to_owned()),
                (true, "submitted".to_owned()),
            ];
            assert_eq!(flow::uses(setup).await, uses);
            assert_eq!(trusted(setup).await, sites);

            // An exact login added during the read makes the choice ambiguous.
            let exact = local(setup, "Exact", SITE, SAVED);
            let call = reuse_portal(setup, &service, &mut link, &prompt, async {
                device(setup, VAULT, Some(&exact)).await;
            })
            .await;
            assert_outcome(setup, call, "failed").await;
            let (card, ()) = tokio::join!(
                asks_here(setup, &service, &prompt),
                exact_empty(&mut link)
            );
            let id = &named(&card["items"], "Exact")["id"];
            let delete = json!({"op":"delete_item","id":id});
            device(setup, VAULT, Some(&delete)).await;

            // Revoked after the password was read, but before the browser
            // could receive it.
            let call = reuse_portal(setup, &service, &mut link, &prompt, async {
                assert_eq!(revoke(setup, &sites[0]).await, json!([]));
            })
            .await;
            assert_outcome(setup, call, "failed").await;
            assert_eq!(flow::uses(setup).await, uses);
            tokio::join!(
                asks_here(setup, &service, &prompt),
                exact_empty(&mut link)
            );
            idle(&service, &mut link).await;
        },
    )
    .await;
}

#[tokio::test]
async fn a_proposed_account_is_used_without_a_card_only_where_it_is_the_trusted_login() {
    isolated(
        "catalog::logins::other_logins::trusted_sites::a_proposed_account_is_used_without_a_card_only_where_it_is_the_trusted_login",
        async |setup| {
            let service = setup.browser.serve();
            let (_, mut link, _) = reader(setup, &[setup.bot]).await;
            use_portal(setup, &service, &mut link, true).await;
            let mut prompt = password_request();
            prompt["account"] = json!("Alex@Example.com");
            let call = reuse_portal(setup, &service, &mut link, &prompt, async {
                assert_eq!(device(setup, REQUESTS, None).await["requests"], json!([]));
            })
            .await;
            service.submission(&inputs(setup, ONCE), None).await;
            assert_outcome(setup, call, "submitted").await;
            let uses = [
                (false, "submitted".to_owned()),
                (true, "submitted".to_owned()),
            ];
            assert_eq!(flow::uses(setup).await, uses);

            // An exact match makes the choice unclear. It is neither used nor
            // shown before the user's own search.
            let rows = json!({"entries":[{"id":format!("{TEAM}/{SECOND_LOGIN}/9"),
                "label":"Exact","username":SECOND_USER}]});
            let exact = json!({"action":"logins","origin":SITE});
            let none = none();
            let (card, ()) = tokio::join!(asks_here(setup, &service, &prompt), async {
                reply(&mut link, &exact, &rows, async {}).await;
                // The card is open. This only looks ahead for the account.
                names(&mut link, &none).await;
            });
            assert_eq!(card["items"], json!([]));
            assert_eq!(card["account"], prompt["account"]);

            // The rest asks at once, whatever is still looked up for it.
            let mut other = prompt.clone();
            other["account"] = json!("sam@example.com");
            let mut forced = prompt.clone();
            forced["choose_login"] = json!(true);
            asks_here(setup, &service, &other).await;
            names(&mut link, &none).await;
            asks_here(setup, &service, &forced).await;
            names(&mut link, &none).await;
            idle(&service, &mut link).await;
            snapshot(setup, &service, BINDING).await;
            setup.store_approvals(setup.bot, &["computer"]).await;
            let (form, _) = Form::pending(setup, &prompt).await;
            names(&mut link, &none).await;
            let cancel = json!({"action":"cancel","id":form.id});
            device(setup, REQUESTS, Some(&cancel)).await;
            assert_outcome(setup, form.call, "cancelled").await;
            setup.store_approvals(setup.bot, &[]).await;

            device(setup, VAULT, Some(&local(setup, "Second", OTHER, SAVED))).await;
            tokio::join!(
                trust_saved(setup, &service, "Second", SAVED),
                names(&mut link, &none)
            );
            assert_eq!(trusted(setup).await.as_array().expect("sites").len(), 2);
            asks_here(setup, &service, &prompt).await;
            names(&mut link, &none).await;
            idle(&service, &mut link).await;
        },
    )
    .await;
}

#[tokio::test]
async fn unclear_live_trust_asks_and_can_be_revoked_offline_while_locked() {
    isolated(
        "catalog::logins::other_logins::trusted_sites::unclear_live_trust_asks_and_can_be_revoked_offline_while_locked",
        async |setup| {
            let service = setup.browser.serve();
            let (node, mut link, provider) = reader(setup, &[setup.bot]).await;
            use_portal(setup, &service, &mut link, true).await;
            let sites = trusted(setup).await;
            let prompt = password_request();

            // Forced review and Manual don't even look for the trusted login.
            let forced = choosing();
            let all = portal(1);
            tokio::join!(asks_here(setup, &service, &forced), names(&mut link, &all));
            snapshot(setup, &service, BINDING).await;
            setup.store_approvals(setup.bot, &["computer"]).await;
            let (form, ()) =
                tokio::join!(Form::request(setup, false, None), names(&mut link, &all));
            let cancel = json!({"action":"cancel","id":form.id});
            device(setup, REQUESTS, Some(&cancel)).await;
            assert_outcome(setup, form.call, "cancelled").await;
            setup.store_approvals(setup.bot, &[]).await;

            // The reader answers with an incomplete list, a revised login,
            // no such login, or an exact match to use instead.
            let mut broken = portal(1);
            broken["entries"][1]["value"] = json!(SAVED);
            for rows in [broken, portal(2), json!({"entries":[]})] {
                tokio::join!(asks_here(setup, &service, &prompt), async {
                    exact_empty(&mut link).await;
                    others(&mut link, Some(PORTAL), &rows).await;
                });
            }
            let exact = json!({"action":"logins","origin":SITE});
            let rows = json!({"entries":[{"id":format!("{TEAM}/{SECOND_LOGIN}/9"),"label":"Exact"}]});
            let (card, ()) = tokio::join!(
                asks_here(setup, &service, &prompt),
                reply(&mut link, &exact, &rows, async {})
            );
            named(&card["items"], "Exact");

            // Saving the connection again gives it another revision.
            let edit = json!({"op":"save_provider","epoch":0,"provider":provider,"values":{}});
            let state = device(setup, VAULT, Some(&edit)).await;
            assert_ne!(state["providers"][0]["id"], provider["id"]);
            names(&mut link, &none()).await;
            let rows = portal(1);
            tokio::join!(asks_here(setup, &service, &prompt), async {
                exact_empty(&mut link).await;
                others(&mut link, Some(PORTAL), &rows).await;
            });
            assert_eq!(flow::uses(setup).await, [(false, "submitted".to_owned())]);

            idle(&service, &mut link).await;
            drop(link);
            wait_for_reader(node, false, async || device(setup, VAULT, None).await).await;
            let locked = device(setup, VAULT, Some(&json!({"op":"lock"}))).await;
            assert_eq!(locked["locked"], true);
            assert_eq!(locked["trusted_sites"], sites);
            assert_eq!(revoke(setup, &sites[0]).await, json!([]));
        },
    )
    .await;
}

#[tokio::test]
async fn saved_trust_needs_an_auto_item_and_outlives_a_failed_response() {
    isolated(
        "catalog::logins::other_logins::trusted_sites::saved_trust_needs_an_auto_item_and_outlives_a_failed_response",
        async |setup| {
            let service = setup.browser.serve();
            let key = &setup.device.key;
            let mut ask = local(setup, "Asks", OTHER, SAVED);
            ask["item"]["approval"] = json!("ask");
            device(setup, VAULT, Some(&ask)).await;
            let mut exact = local(setup, "Exact", SITE, ONCE);
            exact["item"]["approval"] = json!("ask");
            let exact = save(setup, &exact, "Exact").await;
            device(
                setup,
                VAULT,
                Some(&local(setup, "Alternate", OTHER, SAVED)),
            )
            .await;

            let form = Form::open(setup, &service, false, None).await;
            let found = device(setup, REQUESTS, Some(&browse_others(&form))).await;
            let asking = trusting(&form, &named(&found["items"], "Asks")["id"]);
            denied(setup, key, REQUESTS, &asking).await;
            // A login already saved for this site needs no trust.
            let mut ordinary = trusting(&form, &exact["id"]);
            denied(setup, key, REQUESTS, &ordinary).await;
            ordinary
                .as_object_mut()
                .expect("decision")
                .remove("other_site");
            denied(setup, key, REQUESTS, &ordinary).await;
            assert_eq!(trusted(setup).await, json!([]));

            // The browser got the password. Its own answer decides nothing.
            let body = trusting(&form, &named(&found["items"], "Alternate")["id"]);
            let args = inputs(setup, SAVED);
            tokio::join!(
                device(setup, REQUESTS, Some(&body)),
                service.submission(&args, Some("ambiguous response"))
            );
            assert_outcome(setup, form.call, "failed").await;
            let sites = trusted(setup).await;
            assert_eq!(
                sites,
                json!([{"id":sites[0]["id"],"bot":setup.bot,"origin":SITE,
                    "name":"Alternate","source":OTHER}])
            );

            let delete = json!({"op":"delete_item","id":exact["id"]});
            let before = device(setup, VAULT, Some(&delete)).await;
            reuse_saved(setup, &service, SAVED).await;
            let after = device(setup, VAULT, None).await;
            assert_eq!(after["items"], before["items"]);
            assert_eq!(after["trusted_sites"], sites);
            // Neither the bot's search nor its own item choice widens.
            let search = format!("/secrets {}", json!({"op":"search","origin":SITE}));
            let text = setup.execute(&search).await.expect("exact matches only");
            assert_eq!(
                serde_json::from_str::<Value>(&text).expect("names"),
                json!({"items":[]})
            );
            snapshot(setup, &service, BINDING).await;
            let alternate = named(&after["items"], "Alternate");
            let pinned = format!("/secrets {}", item_request(&alternate["id"]));
            assert_eq!(setup.execute(&pinned).await, Err(Fault::Forbidden));
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn revised_saved_trust_asks_until_revoked_and_never_follows_the_item() {
    isolated(
        "catalog::logins::other_logins::trusted_sites::revised_saved_trust_asks_until_revoked_and_never_follows_the_item",
        async |setup| {
            let service = setup.browser.serve();
            let key = &setup.device.key;
            let mut item = save(
                setup,
                &local(setup, "Alternate", OTHER, SAVED),
                "Alternate",
            )
            .await;
            trust_saved(setup, &service, "Alternate", SAVED).await;
            let sites = trusted(setup).await;
            let prompt = password_request();

            // Auto again is a new revision, not the one the user reviewed.
            for approval in ["ask", "auto"] {
                item["approval"] = json!(approval);
                let edit =
                    json!({"op":"save_item","epoch":0,"item":item,"values":{"password":SAVED}});
                item = save(setup, &edit, "Alternate").await;
                asks_here(setup, &service, &prompt).await;
                assert_eq!(trusted(setup).await, sites);
            }

            // Stale trust must not fall back to a different, exact login.
            device(setup, VAULT, Some(&local(setup, "Exact", SITE, ONCE))).await;
            let card = asks_here(setup, &service, &prompt).await;
            named(&card["items"], "Exact");
            assert_eq!(flow::uses(setup).await, [(false, "submitted".to_owned())]);

            let body = revocation(&sites[0]);
            denied(setup, &setup.node.key, VAULT, &body).await;
            let unknown = json!({"op":"revoke_trusted_site","id":item["id"]});
            denied(setup, key, VAULT, &unknown).await;
            assert_eq!(trusted(setup).await, sites);
            assert_eq!(revoke(setup, &sites[0]).await, json!([]));
            denied(setup, key, VAULT, &body).await;
            reuse_saved(setup, &service, ONCE).await;
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn two_trusted_logins_ask_until_one_is_revoked() {
    isolated(
        "catalog::logins::other_logins::trusted_sites::two_trusted_logins_ask_until_one_is_revoked",
        async |setup| {
            let service = setup.browser.serve();
            for (name, value) in [("First", SAVED), ("Second", ONCE)] {
                device(setup, VAULT, Some(&local(setup, name, OTHER, value))).await;
            }
            // Consenting to the same login again leaves a single record.
            for _ in 0..2 {
                trust_saved(setup, &service, "First", SAVED).await;
            }
            let first = trusted(setup).await;
            assert_eq!(first.as_array().expect("sites").len(), 1);
            reuse_saved(setup, &service, SAVED).await;

            trust_saved(setup, &service, "Second", ONCE).await;
            let both = trusted(setup).await;
            assert_eq!(both.as_array().expect("sites").len(), 2);
            asks_here(setup, &service, &password_request()).await;
            let left = revoke(setup, named(&both, "First")).await;
            assert_eq!(left, json!([named(&both, "Second")]));
            reuse_saved(setup, &service, ONCE).await;
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn trust_stays_with_one_bot_and_one_origin_in_every_turn() {
    isolated(
        "catalog::logins::other_logins::trusted_sites::trust_stays_with_one_bot_and_one_origin_in_every_turn",
        async |setup| {
            let service = setup.browser.serve();
            // Both bots may use the item. Only one has the user's trust.
            let (other, session, _) = setup.chat_of("other").await;
            let mut shared = local(setup, "Alternate", OTHER, SAVED);
            shared["item"]["bots"] = json!([setup.bot, other]);
            device(setup, VAULT, Some(&shared)).await;
            trust_saved(setup, &service, "Alternate", SAVED).await;

            let prompt = password_request();
            let turn = caused(setup, session, &[other], "user").await[0];
            let context = Context {
                bot: other,
                session,
                turn,
                ..setup.context()
            };
            asks(setup, &service, &context, &Focus::default(), &prompt).await;
            let mut port = prompt.clone();
            port["origin"] = json!(OTHER_PORT);
            asks_here(setup, &service, &port).await;
            reuse_saved(setup, &service, SAVED).await;

            // A schedule uses it as the user's own turn does.
            snapshot(setup, &service, BINDING).await;
            let turn = caused(setup, setup.session, &[setup.bot], "scheduled").await[0];
            let context = Context {
                turn,
                ..setup.context()
            };
            let (action, args) = (format!("/secrets {prompt}"), inputs(setup, SAVED));
            let (result, ()) = tokio::join!(
                tools::execute(&context, &setup.focus, &action),
                service.submission(&args, None)
            );
            assert_eq!(
                serde_json::from_str::<Value>(&result.expect("trusted").text).expect("outcome"),
                json!({"status":"submitted"})
            );
            service.idle().await;
        },
    )
    .await;
}
