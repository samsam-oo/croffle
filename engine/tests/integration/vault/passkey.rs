//! Real WebAuthn ceremonies with a test-only authenticator and paired HTTP devices.

use super::*;
use url::Url;
use webauthn_authenticator_rs::{WebauthnAuthenticator, softpasskey::SoftPasskey};

pub(super) const PASSKEY: &str = "/api/vault/passkey";
const ORIGIN: &str = "http://localhost";

pub(super) async fn post(
    setup: &Setup,
    key: &str,
    path: &str,
    body: &Value,
    expected: u16,
) -> Value {
    let response = support::request_with_body(
        setup.harness.addr(),
        "POST",
        path,
        &[
            &format!("Authorization: Bearer {key}"),
            "Origin: http://localhost",
            "Content-Type: application/json",
        ],
        &body.to_string(),
    )
    .await;
    private_free(&response.body);
    response.assert_security_headers();
    assert_eq!(response.status, expected, "{path}");
    serde_json::from_str(&response.body).expect("response")
}

pub(super) async fn enroll(setup: &Setup) -> SoftPasskey {
    let mut client = SoftPasskey::new(true);
    let key = &setup.device.key;
    let mut prompt = post(
        setup,
        key,
        PASSKEY,
        &json!({"op":"begin_registration"}),
        200,
    )
    .await;
    let credential = client
        .do_registration(
            Url::parse(ORIGIN).expect("origin"),
            serde_json::from_value(prompt["options"].take()).expect("registration options"),
        )
        .expect("registration");
    let register = json!({"op":"register", "token":prompt["token"], "credential":credential});
    assert_eq!(
        post(setup, key, PASSKEY, &register, 200).await["origin"],
        ORIGIN
    );
    client
}

pub(super) async fn sign(setup: &Setup, client: &mut SoftPasskey, operation: &Value) -> Value {
    let mut prompt = post(setup, &setup.device.key, PASSKEY, operation, 200).await;
    let credential = client
        .do_authentication(
            Url::parse(ORIGIN).expect("origin"),
            serde_json::from_value(prompt["options"].take()).expect("authentication options"),
        )
        .expect("assertion");
    json!({"token":prompt["token"], "credential":credential})
}

#[tokio::test]
async fn manual_proof_cannot_change_device_consent_or_request() {
    isolated(
        "passkey::manual_proof_cannot_change_device_consent_or_request",
        async |setup| {
        let service = setup.browser.serve();
        let key = &setup.device.key;
        let mut client = enroll(setup).await;
        let form = Form::open(setup, &service, true, None).await;
        let operation = json!({"op":"approve", "id":form.id, "origin":SITE});
        let mut body = form.manual(ONCE);
        post(setup, key, REQUESTS, &body, 403).await;
        body["passkey"] = sign(setup, &mut client, &operation).await;
        post(setup, &setup.other.key, REQUESTS, &body, 403).await;
        // An attempted use from another device consumes the token.
        post(setup, key, REQUESTS, &body, 403).await;
        body["passkey"] = sign(setup, &mut client, &operation).await;
        body["save"] = json!(true);
        post(setup, key, REQUESTS, &body, 403).await;
        body = form.manual(ONCE);
        body["passkey"] = sign(setup, &mut client, &operation).await;
        device(setup, REQUESTS, Some(&json!({"action":"cancel", "id":form.id}))).await;
        let result = finished(form.call).await.expect("cancel");
        assert_eq!(serde_json::from_str::<Value>(&result).expect("outcome"), json!({"status":"cancelled"}));
        post(setup, key, REQUESTS, &body, 409).await;
        let next = Form::open(setup, &service, false, None).await;
        body["id"] = next.id.clone();
        post(setup, key, REQUESTS, &body, 403).await;
        let operation = json!({"op":"approve", "id":next.id, "origin":SITE});
        body["passkey"] = sign(setup, &mut client, &operation).await;
        let args = json!({"bot_id":setup.bot, "origin":SITE, "binding":BINDING, "inputs":[["password",ONCE]]});
        let (_, ()) = tokio::join!(post(setup, key, REQUESTS, &body, 200), service.submission(&args, None));
        let result = finished(next.call).await.expect("submitted");
        assert_eq!(serde_json::from_str::<Value>(&result).expect("outcome"), json!({"status":"submitted"}));
        post(setup, key, REQUESTS, &body, 409).await;
            // A different live turn in the same chat cannot inherit this
            // signature, even if the original waiter has not polled yet.
            let stale = Form::open(setup, &service, false, None).await;
            let operation = json!({"op":"approve", "id":stale.id, "origin":SITE});
            let mut body = stale.manual(ONCE);
            body["passkey"] = sign(setup, &mut client, &operation).await;
            setup.update(setup.start, false, HOUR).await;
            post(setup, key, REQUESTS, &body, 409).await;
            assert!(matches!(finished(stale.call).await, Err(Fault::Conflict)));
            // A bare ai_started, with no preceding input, is not a user.
            let search = json!({"op":"search", "origin":SITE});
            assert!(matches!(
                finished(setup.spawn(setup.start, &format!("/secrets {search}"))).await,
                Err(Fault::Forbidden)
            ));
            sealed(setup, 0).await;
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn auto_grants_and_provider_expansion_require_their_own_proof() {
    isolated(
        "passkey::auto_grants_and_provider_expansion_require_their_own_proof",
        async |setup| {
        let key = &setup.device.key;
        let create = json!({"op":"save_provider", "epoch":0, "provider":{
            "id":"", "name":"Work", "kind":"op", "node":null, "bots":[],
            "fields":[{"id":"token", "label":"Service account token", "kind":"api_key"}]
        }, "values":{"token":TOKEN}});
        let mut provider = device(setup, VAULT, Some(&create)).await["providers"][0].take();
        provider["bots"] = json!([setup.bot]);
        let mut expand = json!({"op":"save_provider", "epoch":0, "provider":provider, "values":{}});
        let mut client = enroll(setup).await;
        post(setup, key, VAULT, &expand, 403).await;
        let item = json!({"id":"", "name":"Login", "origin":SITE, "fields":[password()],
            "bots":[setup.bot], "approval":"auto", "expires_at":null, "provider":null});
        let mut save = json!({"op":"save_item", "epoch":0, "item":item, "values":{"password":SAVED}});
        post(setup, key, VAULT, &save, 403).await;
        let operation = json!({"op":"approve_grant", "epoch":0, "item":item});
        expand["passkey"] = sign(setup, &mut client, &operation).await;
        post(setup, key, VAULT, &expand, 403).await;
        expand["passkey"] = sign(setup, &mut client, &json!({"op":"approve_grant", "epoch":0, "provider":provider})).await;
        assert_eq!(post(setup, key, VAULT, &expand, 200).await["providers"][0]["bots"], json!([setup.bot]));
        save["passkey"] = sign(setup, &mut client, &operation).await;
        save["item"]["origin"] = json!("https://elsewhere.example.com");
        post(setup, key, VAULT, &save, 403).await;
        save["item"] = item;
        post(setup, key, VAULT, &save, 403).await;
        save["passkey"] = sign(setup, &mut client, &operation).await;
        let saved = post(setup, key, VAULT, &save, 200).await;
        let id = &saved["items"][0]["id"];
        post(setup, key, VAULT, &save, 403).await;
        let mut edited = saved["items"][0].clone();
        edited["name"] = json!("New name");
        post(setup, key, VAULT, &json!({"op":"save_item", "epoch":0, "item":edited, "values":{}}), 403).await;

        // Using this already-authorized item in Auto needs no interactive proof.
        let service = setup.browser.serve();
        snapshot(setup, &service, BINDING).await;
        let prompt = json!({"op":"request", "title":"Sign in", "origin":SITE, "item_id":id,
            "fields":[{"id":"password", "kind":"password", "label":"Password", "target":"password"}]});
        let call = setup.spawn(setup.turn, &format!("/secrets {prompt}"));
        let args = json!({"bot_id":setup.bot, "origin":SITE, "binding":BINDING, "inputs":[["password",SAVED]]});
        service.submission(&args, None).await;
        let result = finished(call).await.expect("auto submit");
        assert_eq!(serde_json::from_str::<Value>(&result).expect("outcome"), json!({"status":"submitted"}));
        service.idle().await;
        },
    )
    .await;
}
