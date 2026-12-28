//! Private forms discover a connection independently of any bot lookup. Only
//! the chosen account may be read, and only for that form and site.

use super::*;

pub(super) fn listing(version: u32) -> Value {
    json!({"entries":[{"id":format!("{TEAM}/{LOGIN}/{version}"),"label":"Fixture Login"}]})
}

async fn offer(
    setup: &Setup,
    service: &BrowserService,
    link: &mut Node,
    provider: &Value,
) -> (Form, Value) {
    let action = json!({"action":"logins","origin":SITE});
    let accounts = listing(1);
    let before_reply = async {
        assert_eq!(device(setup, REQUESTS, None).await["requests"], json!([]));
    };
    let (form, ()) = tokio::join!(
        Form::open(setup, service, true, None),
        reply(link, &action, &accounts, before_reply)
    );
    let pending = device(setup, REQUESTS, None).await;
    let text = pending.to_string();
    assert!(!text.contains(TEAM) && !text.contains(LOGIN));
    let card = &pending["requests"][0];
    assert_eq!(card["id"], form.id);
    assert!(card.get("one_password_unavailable").is_none());
    let [account] = card["items"].as_array().expect("choices").as_slice() else {
        panic!("expected just the connected login");
    };
    assert!(
        account["id"]
            .as_str()
            .is_some_and(|id| id.starts_with("op:"))
    );
    assert_eq!(account["provider"], provider["id"]);
    assert_eq!(account["name"], "Fixture Login · Work");
    assert_eq!(account["approval"], "ask");
    assert_eq!(account["origin"], SITE);
    assert_eq!(account["fields"][0]["id"], "password");
    assert_eq!(account["fields"][0]["kind"], "password");
    let body = json!({"id":form.id,"action":"submit","item_id":account["id"],"once":true});
    (form, body)
}

async fn resolve(link: &mut Node, final_version: u32) {
    let action = json!({"action":"logins","origin":SITE});
    reply(link, &action, &listing(1), async {}).await;
    let reference = format!("op://{TEAM}/{LOGIN}/password");
    let fields = json!({"entries":[{
        "id":"password","label":"Password","kind":"password","reference":reference
    }]});
    reply(
        link,
        &json!({"action":"fields","vault":TEAM,"item":LOGIN}),
        &fields,
        async {},
    )
    .await;
    let frame = link.next().await;
    assert_eq!(frame.kind, "vault");
    let request: Value = serde_json::from_slice(&frame.data).expect("private request");
    assert!(request == json!({"kind":"op","config":{"token":TOKEN},"reference":reference}));
    link.send(Frame {
        kind: "vault_result".into(),
        id: frame.id,
        data: ONCE.as_bytes().to_vec(),
        ..Frame::default()
    })
    .await;
    reply(link, &action, &listing(final_version), async {}).await;
}

#[tokio::test]
async fn private_form_offers_a_live_login_without_search_or_saving() {
    isolated(
        "catalog::logins::private_form_offers_a_live_login_without_search_or_saving",
        async |setup| {
            let service = setup.browser.serve();
            let (_, mut link, provider) = reader(setup, &[setup.bot]).await;
            let (form, body) = offer(setup, &service, &mut link, &provider).await;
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
                resolve(&mut link, 1)
            );
            denied(setup, &setup.device.key, REQUESTS, &body).await;
            let state = device(setup, VAULT, None).await;
            assert_eq!(state["items"], json!([]));
            assert_eq!(state["providers"], json!([provider]));
            sealed(setup, 1).await;

            // Even with a fresh snapshot and Computer use on Auto, a bot
            // cannot promote a device's live choice to a saved grant.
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
                let (form, body) = offer(setup, &service, &mut link, &provider).await;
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
                    resolve(&mut link, 2).await;
                }
                let text = finished(form.call).await.expect("fixed outcome");
                private_free(&text);
                assert_eq!(
                    serde_json::from_str::<Value>(&text).expect("status"),
                    json!({"status":"failed"})
                );
            }
            let (form, body) = offer(setup, &service, &mut link, &provider).await;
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
            assert_eq!(pending["requests"][0]["one_password_unavailable"], true);
            let body = form.manual(ONCE);
            form.submit(setup, &service, &body, ONCE).await;
        },
    )
    .await;
}
