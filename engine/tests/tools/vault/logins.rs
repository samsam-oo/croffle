//! Private forms discover a connection independently of any bot lookup. Only
//! the chosen account may be read, and only for that form and site.

use super::*;

#[path = "other_logins.rs"]
mod other_logins;

pub(super) fn listing(version: u32) -> Value {
    json!({"entries":[{"id":format!("{TEAM}/{LOGIN}/{version}"),"label":"Fixture Login"}]})
}

async fn offer(
    setup: &Setup,
    service: &BrowserService,
    link: &mut Node,
    provider: &Value,
    first: bool,
) -> (Form, Value) {
    setup.store_approvals(setup.bot, &[]).await;
    snapshot(setup, service, BINDING).await;
    setup.store_approvals(setup.bot, &["computer"]).await;
    let action = json!({"action":"all_logins"});
    let accounts = on_site(&listing(1));
    let before_reply = async {
        assert_eq!(device(setup, REQUESTS, None).await["requests"], json!([]));
    };
    let (form, ()) = tokio::join!(Form::request(setup, true, None), async {
        reply(link, &action, &accounts, before_reply).await;
        // Later the engine knows that this version of it has none.
        if first {
            let id = format!("{TEAM}/{LOGIN}/1");
            usernames(link, &[(&id, Value::Null)]).await;
        }
    });
    let pending = device(setup, REQUESTS, None).await;
    let text = pending.to_string();
    assert!(!text.contains(TEAM) && !text.contains(LOGIN));
    let card = &pending["requests"][0];
    assert_eq!(card["id"], form.id);
    assert!(card.get("live_logins_unavailable").is_none());
    let [account] = card["items"].as_array().expect("choices").as_slice() else {
        panic!("expected just the connected login");
    };
    assert!(
        account["id"]
            .as_str()
            .is_some_and(|id| id.starts_with("op:"))
    );
    assert_eq!(account["provider"], provider["id"]);
    // Without a username only the title, never one made of the connection.
    assert_eq!(account["name"], "Fixture Login");
    assert_eq!(account["approval"], "ask");
    assert_eq!(account["origin"], SITE);
    assert_eq!(account["fields"][0]["id"], "password");
    assert_eq!(account["fields"][0]["kind"], "password");
    let body = json!({"id":form.id,"action":"submit","item_id":account["id"],"once":true});
    (form, body)
}

async fn resolve(
    link: &mut Node,
    final_version: u32,
    credentials: &[(&str, &str)],
    before_confirmation: impl Future<Output = ()>,
) {
    let action = json!({"action":"logins","origin":SITE});
    reply(link, &action, &listing(1), async {}).await;
    read_credentials(link, credentials).await;
    reply(link, &action, &listing(final_version), before_confirmation).await;
}

async fn read_credentials(link: &mut Node, credentials: &[(&str, &str)]) {
    let fields = json!({"entries":[
        {"id":"username","label":"Username","kind":"text",
            "reference":format!("op://{TEAM}/{LOGIN}/username")},
        {"id":"password","label":"Password","kind":"password",
            "reference":format!("op://{TEAM}/{LOGIN}/password")}
    ]});
    reply(
        link,
        &json!({"action":"fields","vault":TEAM,"item":LOGIN}),
        &fields,
        async {},
    )
    .await;
    for (id, value) in credentials {
        let reference = format!("op://{TEAM}/{LOGIN}/{id}");
        answer(
            link,
            json!({"kind":"op","config":{"token":TOKEN},"reference":reference}),
            value.as_bytes().to_vec(),
            async {},
        )
        .await;
    }
}

#[tokio::test]
async fn direct_auto_login_fills_a_nameless_password_step() {
    isolated(
        "catalog::logins::direct_auto_login_fills_a_nameless_password_step",
        async |setup| {
            let service = setup.browser.serve();
            let (_, mut link, _) = reader(setup, &[setup.bot]).await;
            let input = json!({"target":"@fill:1","type":"password"});
            direct_snapshot(setup, &service, input).await;
            let mut prompt = password_request();
            prompt["fields"][0]["target"] = json!("@fill:1");
            let call = setup.spawn(setup.turn, &format!("/secrets {prompt}"));
            let action = json!({"action":"logins","origin":SITE});
            reply(&mut link, &action, &listing(1), async {}).await;
            resolve(&mut link, 1, &[("password", SAVED)], async {
                assert_eq!(device(setup, REQUESTS, None).await["requests"], json!([]));
            })
            .await;
            let args = json!({"bot_id":setup.bot,"origin":SITE,"binding":BINDING,
                "inputs":[["@fill:1",SAVED]]});
            service.submission(&args, None).await;
            assert_outcome(setup, call, "filled").await;
            assert_eq!(flow::uses(setup).await, [(true, "submitted".to_owned())]);
            assert_eq!(device(setup, VAULT, None).await["items"], json!([]));
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn auto_login_maps_username_to_login_and_rechecks_mode_before_dispatch() {
    isolated(
        "catalog::logins::auto_login_maps_username_to_login_and_rechecks_mode_before_dispatch",
        async |setup| {
            let service = setup.browser.serve();
            let (_, mut link, provider) = reader(setup, &[setup.bot]).await;
            let action = json!({"action":"logins","origin":SITE});
            let accounts = listing(1);
            let credentials = [("username", ONCE), ("password", SAVED)];
            let targets = json!([
                {"form":0,"target":"login","type":"text"},
                {"form":0,"target":"password","type":"password"}
            ]);
            let prompt = json!({"op":"request","title":"Sign in","origin":SITE,"allow_save":true,
            "fields":[
                {"id":"username","kind":"text","label":"Username","target":"login"},
                {"id":"password","kind":"password","label":"Password","target":"password"}
            ]});
            for switch_to_manual in [false, true] {
                snapshot_targets(setup, &service, BINDING, targets.clone()).await;
                let call = setup.spawn(setup.turn, &format!("/secrets {prompt}"));
                reply(&mut link, &action, &accounts, async {}).await;
                resolve(&mut link, 1, &credentials, async {
                    assert_eq!(device(setup, REQUESTS, None).await["requests"], json!([]));
                    if switch_to_manual {
                        setup.store_approvals(setup.bot, &["computer"]).await;
                    }
                })
                .await;
                if switch_to_manual {
                    assert_outcome(setup, call, "failed").await;
                } else {
                    let args = json!({"bot_id":setup.bot,"origin":SITE,"binding":BINDING,
                        "inputs":[["login",ONCE],["password",SAVED]]});
                    service.submission(&args, None).await;
                    assert_outcome(setup, call, "submitted").await;
                }
                assert_eq!(flow::uses(setup).await, [(true, "submitted".to_owned())]);
            }
            let state = device(setup, VAULT, None).await;
            assert_eq!(state["items"], json!([]));
            assert_eq!(state["providers"], json!([provider]));
            sealed(setup, 1).await;
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn private_form_offers_a_live_login_without_search_or_saving() {
    isolated(
        "catalog::logins::private_form_offers_a_live_login_without_search_or_saving",
        async |setup| {
            let service = setup.browser.serve();
            let (_, mut link, provider) = reader(setup, &[setup.bot]).await;
            let (form, body) = offer(setup, &service, &mut link, &provider, true).await;
            for (field, value) in [
                ("once", json!(false)),
                ("save", json!(true)),
                ("item_id", json!(format!("op:{TEAM}/{LOGIN}/1"))),
                ("values", json!({"password":SAVED})),
            ] {
                let mut forged = body.clone();
                forged[field] = value;
                denied(setup, &setup.device.key, REQUESTS, &forged).await;
            }
            tokio::join!(
                form.submit(setup, &service, &body, ONCE),
                resolve(&mut link, 1, &[("password", ONCE)], async {})
            );
            denied(setup, &setup.device.key, REQUESTS, &body).await;
            let state = device(setup, VAULT, None).await;
            assert_eq!(state["items"], json!([]));
            assert_eq!(state["providers"], json!([provider]));
            sealed(setup, 1).await;

            // Even with a fresh snapshot and Computer use on Auto, a bot
            // cannot promote a device's live choice to a saved grant.
            setup.store_approvals(setup.bot, &[]).await;
            snapshot(setup, &service, BINDING).await;
            let action = format!("/secrets {}", item_request(&body["item_id"]));
            assert!(matches!(
                setup.execute(&action).await,
                Err(Fault::Forbidden | Fault::Invalid)
            ));
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn live_choice_fails_closed_on_site_revision_or_grant_change() {
    isolated(
        "catalog::logins::live_choice_fails_closed_on_site_revision_or_grant_change",
        async |setup| {
            let service = setup.browser.serve();
            let (_, mut link, mut provider) = reader(setup, &[setup.bot]).await;
            for removed in [true, false] {
                let (form, body) = offer(setup, &service, &mut link, &provider, removed).await;
                device(setup, REQUESTS, Some(&body)).await;
                if removed {
                    // The selected account no longer lists the bound site.
                    reply(
                        &mut link,
                        &json!({"action":"logins","origin":SITE}),
                        &json!({"entries":[]}),
                        async {},
                    )
                    .await;
                } else {
                    // The item changed while the password was being read.
                    resolve(&mut link, 2, &[("password", ONCE)], async {}).await;
                }
                let text = finished(form.call).await.expect("fixed outcome");
                private_free(&text);
                assert_eq!(
                    serde_json::from_str::<Value>(&text).expect("status"),
                    json!({"status":"failed"})
                );
            }
            let (form, body) = offer(setup, &service, &mut link, &provider, false).await;
            provider["bots"] = json!([]);
            let edit = json!({"op":"save_provider","epoch":0,"provider":provider,"values":{}});
            device(setup, VAULT, Some(&edit)).await;
            let pending = device(setup, REQUESTS, None).await;
            assert!(!pending.to_string().contains("Fixture Login"));
            denied(setup, &setup.device.key, REQUESTS, &body).await;
            device(
                setup,
                REQUESTS,
                Some(&json!({"action":"cancel","id":form.id})),
            )
            .await;
            let text = finished(form.call).await.expect("cancelled");
            private_free(&text);
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn a_kept_name_shows_on_the_card_but_never_signs_in_by_itself() {
    isolated(
        "catalog::logins::a_kept_name_shows_on_the_card_but_never_signs_in_by_itself",
        async |setup| {
            let service = setup.browser.serve();
            let (_, mut link, provider) = reader(setup, &[setup.bot]).await;
            // On Manual the card opens with this site's only login.
            let (form, _) = offer(setup, &service, &mut link, &provider, true).await;
            let cancel = json!({"action":"cancel","id":form.id});
            device(setup, REQUESTS, Some(&cancel)).await;
            assert_outcome(setup, form.call, "cancelled").await;

            // On Auto it would be used without asking, but the reader fails.
            setup.store_approvals(setup.bot, &[]).await;
            let action = json!({"action":"logins","origin":SITE});
            let (form, ()) = tokio::join!(
                Form::open(setup, &service, false, None),
                answer(
                    &mut link,
                    json!({"kind":"op","config":{"token":TOKEN},"browse":action}),
                    Vec::new(),
                    async {}
                )
            );
            let pending = device(setup, REQUESTS, None).await;
            let card = &pending["requests"][0];
            assert_eq!(card["live_logins_unavailable"], true);
            assert_eq!(card["items"][0]["name"], "Fixture Login");
            assert!(flow::uses(setup).await.is_empty());

            // The user can choose it, and it is still read before and after.
            let body = json!({"id":form.id,"action":"submit",
                "item_id":card["items"][0]["id"],"once":true});
            tokio::join!(
                form.submit(setup, &service, &body, ONCE),
                resolve(&mut link, 1, &[("password", ONCE)], async {})
            );
            assert_eq!(flow::uses(setup).await, [(false, "submitted".to_owned())]);
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn unavailable_reader_keeps_manual_entry_available() {
    isolated(
        "catalog::logins::unavailable_reader_keeps_manual_entry_available",
        async |setup| {
            let service = setup.browser.serve();
            let (node, link, _) = reader(setup, &[setup.bot]).await;
            drop(link);
            wait_for_reader(node, false, async || device(setup, VAULT, None).await).await;
            let form = Form::open(setup, &service, false, None).await;
            let pending = device(setup, REQUESTS, None).await;
            assert_eq!(pending["requests"][0]["items"], json!([]));
            assert_eq!(pending["requests"][0]["live_logins_unavailable"], true);
            let body = form.manual(ONCE);
            form.submit(setup, &service, &body, ONCE).await;
        },
    )
    .await;
}
