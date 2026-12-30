//! A local dcli worker projects metadata. A separate node connection lets us
//! observe precisely what the engine asks for alongside an existing op grant.

use super::*;

pub(super) const UUID: &str = "ABCD1234-5678-4000-8000-123456789ABC";
pub(super) const DCLI: &str = r#"#!/bin/sh
set -eu
case "$*" in
  'password -o json'|'password id=ABCD1234-5678-4000-8000-123456789ABC -o json') ;;
  *) exit 1 ;;
esac
[ -z "${OP_SERVICE_ACCOUNT_TOKEN+x}" ] || exit 1
[ "$DASHLANE_SERVICE_DEVICE_KEYS" = dls_test-only_fixture ] || exit 1
echo "$DASHLANE_SERVICE_DEVICE_KEYS" >&2
echo '[{"id":"{ABCD1234-5678-4000-8000-123456789ABC}","title":"Fixture Personal","modificationDatetime":"123","url":"https://signin.example.com/login","login":"test-only-disposable-value","password":"test-only-retained-value"}]'
"#;

#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
#[tokio::test]
async fn local_catalog_exposes_neither_values_nor_saved_links() {
    let client = Catalog::start().await;
    let provider = client.save("dcli", None).await;
    let read = async |action| client.post(&browse(&provider, action)).await;
    assert_eq!(read(json!({"action":"test"})).await, json!({"entries":[]}));
    assert_eq!(
        read(json!({"action":"vaults"})).await,
        json!({"entries":[{"id":"dashlane","label":"Dashlane"}]})
    );
    assert_eq!(
        read(json!({"action":"items","vault":"dashlane"})).await,
        json!({"entries":[{"id":UUID,"label":"Fixture Personal"}]})
    );
    assert_eq!(
        read(json!({"action":"fields","vault":"dashlane","item":UUID})).await,
        json!({"entries":[
            {"id":"username","label":"Username","kind":"text"},
            {"id":"password","label":"Password","kind":"password"}
        ]})
    );
    let wrong = browse(&provider, json!({"action":"items","vault":TEAM}));
    client.rejected(&wrong, 400).await;
    let link = json!({"op":"save_item","epoch":0,"item":{
        "id":"","name":"Login","origin":SITE,"fields":[password()],"bots":[client.bot],
        "approval":"ask","expires_at":null,"provider":provider["id"]
    },"values":{"password":format!("dl://{UUID}/password")}});
    client.rejected(&link, 400).await;
    let overview = accounts::parsed(client.request(None).await, 200);
    assert_eq!(overview["items"], json!([]));
    client.finish().await;
}

async fn metadata(link: &mut Node, action: &Value, listing: &Value) {
    answer(
        link,
        json!({"kind":"dcli","config":{"token":DEVICE_KEYS},"browse":action}),
        listing.to_string().into_bytes(),
        async {},
    )
    .await;
}

fn fields() -> Value {
    json!({"entries":[{
        "id":"password","label":"Password","kind":"password",
        "reference":format!("dl://{UUID}/password")
    }]})
}

async fn discover(op: &mut Node, dcli: &mut Node, logins: &Value) {
    let action = json!({"action":"logins","origin":SITE});
    let work = logins::listing(1);
    tokio::join!(
        reply(op, &action, &work, async {}),
        metadata(dcli, &action, logins)
    );
}

async fn resolve(link: &mut Node, logins: &Value) {
    let action = json!({"action":"logins","origin":SITE});
    metadata(link, &action, logins).await;
    metadata(
        link,
        &json!({"action":"fields","vault":"dashlane","item":UUID}),
        &fields(),
    )
    .await;
    answer(
        link,
        json!({
            "kind":"dcli","config":{"token":DEVICE_KEYS},"reference":format!("dl://{UUID}/password")
        }),
        ONCE.as_bytes().to_vec(),
        async {},
    )
    .await;
    metadata(link, &action, logins).await;
}

#[tokio::test]
async fn sole_dashlane_login_requires_complete_discovery_for_auto() {
    isolated(
        "catalog::dashlane::sole_dashlane_login_requires_complete_discovery_for_auto",
        async |setup| {
            let service = setup.browser.serve();
            let (_, mut op, _) = reader(setup, &[setup.bot]).await;
            let (node, mut dcli) = connect(setup.pool(), setup.harness.addr()).await;
            wait_for_reader(node, true, async || device(setup, VAULT, None).await).await;
            let create = save_provider("dcli", Some(node), setup.bot);
            let before = device(setup, VAULT, Some(&create)).await;
            let action = json!({"action":"logins","origin":SITE});
            let logins = json!({"entries":[{
                "id":format!("dashlane/{UUID}/123"),"label":"Fixture Personal"
            }]});

            // A malformed reply from the other granted reader is not an empty list.
            let invalid = json!({"entries":[{"id":"invalid","label":"Fixture Login"}]});
            let (form, (), ()) = tokio::join!(
                Form::open(setup, &service, true, None),
                reply(&mut op, &action, &invalid, async {}),
                metadata(&mut dcli, &action, &logins)
            );
            let pending = device(setup, REQUESTS, None).await;
            let card = &pending["requests"][0];
            assert_eq!(card["live_logins_unavailable"], true);
            // Meanwhile the names for a search on this card are looked up.
            metadata(
                &mut dcli,
                &json!({"action":"all_logins"}),
                &on_site(&logins),
            )
            .await;
            let [choice] = card["items"].as_array().expect("items").as_slice() else {
                panic!("expected just the Dashlane login");
            };
            assert!(
                choice["id"]
                    .as_str()
                    .expect("login ID")
                    .starts_with("dcli:")
            );
            device(
                setup,
                REQUESTS,
                Some(&json!({"action":"cancel","id":form.id})),
            )
            .await;
            assert_outcome(setup, form.call, "cancelled").await;
            assert!(flow::uses(setup).await.is_empty());

            let empty = json!({"entries":[]});
            tokio::join!(
                auto_password(setup, &service, ONCE),
                reply(&mut op, &action, &empty, async {}),
                async {
                    metadata(&mut dcli, &action, &logins).await;
                    resolve(&mut dcli, &logins).await;
                }
            );
            let state = device(setup, VAULT, None).await;
            assert_eq!(state["items"], json!([]));
            assert_eq!(state["providers"], before["providers"]);
            sealed(setup, 2).await;
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn grants_isolate_catalogs_and_only_the_chosen_login_is_resolved() {
    isolated(
        "catalog::dashlane::grants_isolate_catalogs_and_only_the_chosen_login_is_resolved",
        async |setup| {
            let service = setup.browser.serve();
            let (_, mut op, work) = reader(setup, &[setup.bot]).await;
            let (node, mut dcli) = connect(setup.pool(), setup.harness.addr()).await;
            wait_for_reader(node, true, async || device(setup, VAULT, None).await).await;
            let create = json!({"op":"save_provider","epoch":0,"provider":{
                "id":"","name":"Home","kind":"dcli","node":node,"bots":[],
                "fields":[{"id":"token","label":"Service device keys","kind":"api_key"}]
            },"values":{"token":DEVICE_KEYS}});
            let mut state = device(setup, VAULT, Some(&create)).await;
            let provider = &mut state["providers"][1];
            assert_eq!(provider["kind"], "dcli");
            assert_eq!(
                lookup(setup, json!({"provider_id":provider["id"]})).await,
                Err(Fault::Forbidden)
            );
            provider["bots"] = json!([setup.bot]);
            let edit = json!({"op":"save_provider","epoch":0,"provider":provider,"values":{}});
            let state = device(setup, VAULT, Some(&edit)).await;
            let id = &state["providers"][1]["id"];
            assert_eq!(
                lookup(setup, json!({})).await,
                Ok(json!({"entries":[
                    {"id":work["id"],"name":"1Password"},{"id":id,"name":"Home"}
                ],"next":null}))
            );
            // A well-formed 1Password listing cannot satisfy a Dashlane request.
            let action = json!({"action":"vaults"});
            let wrong = json!({"entries":[{"id":TEAM,"label":"Fixture Team"}]});
            let (result, ()) = tokio::join!(
                lookup(setup, json!({"provider_id":id})),
                metadata(&mut dcli, &action, &wrong)
            );
            assert_eq!(result, Err(Fault::Unavailable));
            let action = json!({"action":"fields","vault":"dashlane","item":UUID});
            let listing = fields();
            let (result, ()) = tokio::join!(
                lookup(
                    setup,
                    json!({"provider_id":id,"vault":"dashlane","item":UUID})
                ),
                metadata(&mut dcli, &action, &listing)
            );
            assert_eq!(
                result,
                Ok(json!({"entries":[{"label":"Password","kind":"password"}],"next":null}))
            );

            let logins = json!({"entries":[{
                "id":format!("dashlane/{UUID}/123"),"label":"Fixture Personal"
            }]});
            let search = format!("/secrets {}", json!({"op":"search","origin":SITE}));
            let (result, ()) = tokio::join!(
                setup.execute(&search),
                discover(&mut op, &mut dcli, &logins)
            );
            let text = result.expect("matching accounts");
            private_free(&text);
            assert_eq!(
                serde_json::from_str::<Value>(&text).expect("names only"),
                json!({"items":[],"live_logins":[
                    {"name":"Fixture Login"},{"name":"Fixture Personal · Home"}
                ]})
            );
            let (form, ()) = tokio::join!(
                Form::open(setup, &service, true, None),
                discover(&mut op, &mut dcli, &logins)
            );
            let pending = device(setup, REQUESTS, None).await;
            let text = pending.to_string();
            assert!(!text.contains(UUID) && !text.contains(LOGIN));
            let choices = pending["requests"][0]["items"].as_array().expect("choices");
            let [first, chosen] = choices.as_slice() else {
                panic!("expected both logins");
            };
            assert_eq!(first["provider"], work["id"]);
            assert_eq!(&chosen["provider"], id);
            assert_eq!(chosen["origin"], SITE);
            assert_eq!(chosen["approval"], "ask");
            let choice = chosen["id"].as_str().expect("request-local id");
            assert!(choice.starts_with("dcli:"));
            let body = json!({"id":form.id,"action":"submit","item_id":choice,"once":true});
            let mut save = body.clone();
            save["save"] = json!(true);
            denied(setup, &setup.device.key, REQUESTS, &save).await;
            tokio::join!(
                form.submit(setup, &service, &body, ONCE),
                resolve(&mut dcli, &logins)
            );
            denied(setup, &setup.device.key, REQUESTS, &body).await;
            assert_eq!(flow::uses(setup).await, [(false, "submitted".to_owned())]);
            assert_eq!(device(setup, VAULT, None).await["items"], json!([]));
            sealed(setup, 2).await;
            snapshot(setup, &service, BINDING).await;
            let action = format!("/secrets {}", item_request(&chosen["id"]));
            assert!(matches!(
                setup.execute(&action).await,
                Err(Fault::Forbidden | Fault::Invalid)
            ));
            service.idle().await;
        },
    )
    .await;
}
