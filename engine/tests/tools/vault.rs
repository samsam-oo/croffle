//! `/secrets` from a live private turn, through paired RPC devices and the
//! default browser's service socket. Only the browser may see the inputs.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use croffle_engine::{ai, secrets};

use super::*;
use crate::support::accounts::{self, Device};
use crate::support::{self, BrowserService, RawResponse};

#[path = "vault/catalog.rs"]
mod catalog;
#[path = "vault/channel.rs"]
mod channel;
#[path = "vault/commands.rs"]
mod commands;
#[path = "vault/control.rs"]
mod control;
#[path = "vault/desktop.rs"]
mod desktop;
#[path = "vault/flow.rs"]
mod flow;
#[path = "vault/login.rs"]
mod login;
#[path = "vault/mcp_secret_templates.rs"]
mod mcp_secret_templates;
#[path = "vault/plain.rs"]
mod plain;
#[path = "vault/search.rs"]
mod search;
#[path = "vault/session.rs"]
mod session;

const VAULT: &str = "/api/vault";
const REQUESTS: &str = "/api/vault/requests";
const SITE: &str = "https://signin.example.com";
const BINDING: &str = "0123456789abcdef0123456789abcdef";
const ONCE: &str = "test-only-disposable-value";
const SAVED: &str = "test-only-retained-value";
const TOKEN: &str = "test-only-provider-token";
const REFERENCE: &str = "op://example-vault/example-login/example-password";
const BWS_REFERENCE: &str = "00000000-0000-4000-8000-000000000001";
const DEVICE_KEYS: &str = "dls_test-only_fixture";
/// What starts a turn besides the user's message in the app.
const AUTOMATIC: [&str; 8] = [
    "scheduled",
    "check_back",
    "assignment",
    "bot_message",
    "report",
    "notice",
    "job_done",
    "channel",
];
const PRIVATE: [&str; 8] = [
    ONCE,
    SAVED,
    TOKEN,
    REFERENCE,
    BWS_REFERENCE,
    "op://",
    DEVICE_KEYS,
    "dl://",
];

fn private_free(text: &str) {
    assert!(
        PRIVATE.iter().all(|value| !text.contains(value)),
        "private input leaked"
    );
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var_os(ai::HOME).expect("private AI home"))
}

/// Both engine keys and provider configuration are process-wide. Keep each
/// test in a separate process with no access to an operator's real provider.
async fn isolated(test: &str, run: impl AsyncFnOnce(&Setup)) {
    isolated_with(test, &[], run).await;
}

async fn isolated_with(test: &str, env: &[(&str, &str)], run: impl AsyncFnOnce(&Setup)) {
    const CHILD: &str = "CROFFLE_TEST_VAULT";
    if std::env::var_os(CHILD).is_some() {
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::DEBUG)
            .init();
        let mut setup =
            Setup::start_with(ApprovalMode::Auto, Ai::new(home()), catalog::ingress()).await;
        secrets::initialize(setup.pool()).await.expect("engine key");
        // Unlike ordinary browser calls, a secure request needs a turn
        // linked to this device's actual private message.
        let event = |kind: &str, text: String| v1::Event {
            kind: kind.to_owned(),
            bot_id: setup.bot,
            session_id: setup.session,
            text,
            ..v1::Event::default()
        };
        let user = setup
            .events
            .append(setup.device.id, event("user", "Sign in".into()))
            .await
            .expect("ask to sign in");
        setup.turn = setup
            .events
            .append(
                setup.device.id,
                event("ai_started", user.cursor.to_string()),
            )
            .await
            .expect("linked turn")
            .cursor;
        setup.update(setup.turn, false, HOUR).await;
        run(&setup).await;
        catalog::assert_unlogged(setup.pool(), &[]).await;
        accounts::finish(setup.harness).await;
        return;
    }
    let temp = tempfile::tempdir().expect("private engine directory");
    let program = temp.path().join("op");
    fs::write(&program, "#!/bin/sh\n: > \"$0.called\"\nexit 1\n").expect("write provider probe");
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).expect("executable probe");
    let (_, module) = module_path!().split_once("::").expect("crate prefix");
    let name = format!("{module}::{test}");
    let mut command = tokio::process::Command::new(std::env::current_exe().expect("test binary"));
    command
        .args([name.as_str(), "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, "1")
        .envs(env.iter().copied())
        .env(ai::HOME, temp.path().join("ai"))
        .env_remove(secrets::KEY_VAR)
        .env(
            "CROFFLE_VAULT_PROVIDERS",
            json!([{"kind":"op", "program":program}, {"kind":"bws", "program":program}])
                .to_string(),
        )
        .kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(120), command.output())
        .await
        .expect("child test ends in time")
        .expect("run child test");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    private_free(&stdout);
    private_free(&stderr);
    for marker in catalog::LIVE_METADATA {
        assert!(
            !stdout.contains(marker) && !stderr.contains(marker),
            "catalog metadata logged"
        );
    }
    assert!(
        output.status.success() && stdout.contains("test result: ok. 1 passed"),
        "child test failed:\n{stdout}\n{stderr}"
    );
    assert!(
        !program.with_extension("called").exists(),
        "provider was invoked without a fill"
    );
}

async fn request(
    setup: &Setup,
    key: Option<&str>,
    path: &str,
    body: Option<&Value>,
) -> RawResponse {
    let header = key.map(|key| format!("Authorization: Bearer {key}"));
    let mut headers: Vec<_> = header.as_deref().into_iter().collect();
    let addr = setup.harness.addr();
    let response = if let Some(body) = body {
        headers.push("Content-Type: application/json");
        support::request_with_body(addr, "POST", path, &headers, &body.to_string()).await
    } else {
        support::request(addr, "GET", path, &headers).await
    };
    private_free(&response.body);
    response
}

/// Exercise the isolated harness's trusted proxy with a LAN client and an
/// HTTP page on a non-loopback host. The form destination remains HTTPS.
/// The synthetic RFC1918 address is intentional: plain-HTTP Vault access
/// requires a local/private client; a TEST-NET address would be denied.
async fn lan_device(setup: &Setup, path: &str, body: Option<&Value>) -> Value {
    let method = if body.is_some() { "POST" } else { "GET" };
    let body = body.map(Value::to_string).unwrap_or_default();
    let proxy = format!("X-Croffle-Proxy-Key: {}", catalog::PROXY);
    let authorization = format!("Authorization: Bearer {}", setup.device.key);
    let response = support::request_with_body(
        setup.harness.addr(),
        method,
        path,
        &[
            "Host: engine.example.com:8080",
            "Origin: http://engine.example.com:8080",
            &proxy,
            "X-Forwarded-For: 10.0.1.42",
            &authorization,
            "Content-Type: application/json",
        ],
        &body,
    )
    .await;
    private_free(&response.body);
    device_json(path, &response)
}

async fn device(setup: &Setup, path: &str, body: Option<&Value>) -> Value {
    let response = request(setup, Some(&setup.device.key), path, body).await;
    device_json(path, &response)
}

fn device_json(path: &str, response: &RawResponse) -> Value {
    assert_eq!(response.status, 200, "{path}: {}", response.body);
    serde_json::from_str(&response.body).expect("JSON response")
}

async fn denied(setup: &Setup, key: &str, path: &str, body: &Value) {
    let response = request(setup, Some(key), path, Some(body)).await;
    assert!(
        (400..500).contains(&response.status),
        "{path}: {}",
        response.status
    );
}

fn password() -> Value {
    json!({"id":"password", "kind":"password", "label":"Password"})
}

fn password_request() -> Value {
    json!({"op":"request", "title":"Sign in", "origin":SITE,
        "fields":[{"id":"password", "kind":"password", "label":"Password", "target":"password"}]})
}

fn item_request(id: &Value) -> Value {
    let mut prompt = password_request();
    prompt["item_id"] = id.clone();
    prompt
}

struct Form {
    call: JoinHandle<Result<String, Fault>>,
    id: Value,
}

async fn snapshot(setup: &Setup, service: &BrowserService, binding: &str) {
    let targets = json!([{"form":0, "target":"password", "type":"password"}]);
    snapshot_targets(setup, service, binding, targets).await;
}

async fn snapshot_targets(setup: &Setup, service: &BrowserService, binding: &str, targets: Value) {
    let header = json!({"binding":binding, "origin":SITE, "targets":targets});
    let shown = snapshot_header(setup, service, header).await;
    assert!(shown.contains("Secure form targets: "));
}

async fn direct_snapshot(setup: &Setup, service: &BrowserService, input: Value) {
    let header = json!({"binding":BINDING, "origin":SITE, "targets":[], "direct":[input]});
    let shown = snapshot_header(setup, service, header).await;
    assert!(shown.contains("Secure fill targets:") && shown.contains("@fill:1"));
}

async fn snapshot_header(setup: &Setup, service: &BrowserService, header: Value) -> String {
    let call = setup.spawn(setup.turn, r#"/browser {"type":"snapshot"}"#);
    let browser = service.next().await;
    assert_eq!(browser.bot, setup.bot);
    assert_eq!(browser.action, json!({"type":"snapshot"}));
    browser
        .answer(
            &format!("Croffle-private-form/1 {header}\nurl: {SITE}/"),
            false,
            &[],
        )
        .await;
    let shown = finished(call).await.expect("browser snapshot");
    private_free(&shown);
    assert!(!shown.contains(header["binding"].as_str().expect("binding")));
    shown
}

async fn auto_password(setup: &Setup, service: &BrowserService, expected: &str) {
    snapshot(setup, service, BINDING).await;
    let mut prompt = password_request();
    prompt["allow_save"] = json!(true);
    let call = setup.spawn(setup.turn, &format!("/secrets {prompt}"));
    let args = json!({"bot_id":setup.bot, "origin":SITE, "binding":BINDING,
        "inputs":[["password",expected]]});
    service.submission(&args, None).await;
    assert_outcome(setup, call, "submitted").await;
    assert_eq!(flow::uses(setup).await, [(true, "submitted".to_owned())]);
}

async fn assert_outcome(setup: &Setup, call: JoinHandle<Result<String, Fault>>, status: &str) {
    let text = finished(call).await.expect("fixed outcome");
    private_free(&text);
    assert_eq!(
        serde_json::from_str::<Value>(&text).expect("outcome"),
        json!({"status":status})
    );
    assert_eq!(device(setup, REQUESTS, None).await["requests"], json!([]));
}

impl Form {
    async fn open(
        setup: &Setup,
        service: &BrowserService,
        allow_save: bool,
        item: Option<&Value>,
    ) -> Self {
        snapshot(setup, service, BINDING).await;
        Self::request(setup, allow_save, item).await
    }

    async fn request(setup: &Setup, allow_save: bool, item: Option<&Value>) -> Self {
        let mut prompt = password_request();
        if allow_save {
            prompt["allow_save"] = json!(true);
        }
        if let Some(id) = item {
            prompt["item_id"] = id.clone();
        }
        let (request, form) = Self::pending(setup, &prompt).await;
        assert!(form.get("direct").is_none());
        assert_eq!(form["fields"], prompt["fields"]);
        assert_eq!(form["allow_save"], allow_save);
        if let Some(id) = item {
            assert_eq!(&form["items"][0]["id"], id);
        }
        request
    }

    async fn pending(setup: &Setup, prompt: &Value) -> (Self, Value) {
        let call = setup.spawn(setup.turn, &format!("/secrets {prompt}"));
        let form = tokio::time::timeout(WAIT, async {
            loop {
                let mut open = device(setup, REQUESTS, None).await;
                if let Some(form) = open["requests"].as_array_mut().expect("requests").pop() {
                    return form;
                }
                assert!(!call.is_finished(), "tool ended before showing the form");
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("form in time");
        assert_eq!(form["session"], setup.session);
        assert_eq!(form["bot"], setup.bot);
        assert_eq!(form["origin"], SITE);
        assert_eq!(form["item_id"], prompt["item_id"]);
        assert!(form["id"].as_str().is_some_and(|id| !id.is_empty()));
        let request = Self {
            call,
            id: form["id"].clone(),
        };
        (request, form)
    }

    fn manual(&self, value: &str) -> Value {
        json!({"id":self.id, "action":"submit", "values":{"password":value}})
    }

    async fn submit(self, setup: &Setup, service: &BrowserService, body: &Value, expected: &str) {
        let args = json!({"bot_id":setup.bot, "origin":SITE, "binding":BINDING, "inputs":[["password",expected]]});
        let (response, ()) = tokio::join!(
            lan_device(setup, REQUESTS, Some(body)),
            service.submission(&args, None)
        );
        assert_eq!(response, json!({"ok":true}));
        let text = finished(self.call).await.expect("completed form");
        private_free(&text);
        assert_eq!(
            serde_json::from_str::<Value>(&text).expect("outcome"),
            json!({"status":"submitted"})
        );
        assert_eq!(
            lan_device(setup, REQUESTS, None).await["requests"],
            json!([])
        );
    }
}

async fn sealed(setup: &Setup, count: usize) {
    let files: Vec<String> = sqlx::query_scalar("SELECT generation FROM croffle.vault_entries")
        .fetch_all(setup.pool())
        .await
        .expect("sealed generations");
    assert_eq!(files.len(), count);
    for generation in files {
        let bytes = fs::read(home().join("vault").join(generation)).expect("sealed file");
        assert!(!bytes.is_empty());
        private_free(&String::from_utf8_lossy(&bytes));
    }
    if count > 0 {
        crate::fakes::assert_no_secret(setup.pool(), &[], &PRIVATE).await;
    }
}

/// Retired URLs stay absent; RPC writes reject cross-origin handshakes and
/// oversized domain arguments, even on a local connection.
#[tokio::test]
async fn vault_writes_require_a_device_and_reject_cross_origin_requests() {
    let setup = Setup::start().await;
    let addr = setup.harness.addr();
    for path in [VAULT, REQUESTS] {
        for (key, status) in [(None, 401), (Some(setup.node.key.as_str()), 403)] {
            assert_eq!(
                request(&setup, key, path, Some(&json!({}))).await.status,
                status
            );
        }
        let bearer = format!("Authorization: Bearer {}", setup.device.key);
        let json = "Content-Type: application/json";
        support::raw_request(addr, "POST", &format!("{path}?token=x"), &[&bearer, json])
            .await
            .assert_json(404, r#"{"error":"not_found"}"#);
        support::request_with_body(
            addr,
            "POST",
            path,
            &[&bearer, json, "Origin: https://other.example.com"],
            "{}",
        )
        .await
        .assert_json(403, r#"{"error":"forbidden"}"#);
        let oversized = json!({"padding":"a".repeat(1024 * 1024)}).to_string();
        support::request_with_body(addr, "POST", path, &[&bearer, json], &oversized)
            .await
            .assert_json(413, r#"{"error":"payload_too_large"}"#);
    }
    setup.harness.finish().await;
}

#[tokio::test]
async fn one_shot_is_private_and_cannot_be_saved_or_replayed() {
    isolated(
        "one_shot_is_private_and_cannot_be_saved_or_replayed",
        async |setup| {
            let service = setup.browser.serve();
            let owner = Device::owner(&setup.harness).await;
            let member = owner.invite("bob").await;
            let form = Form::open(setup, &service, false, None).await;
            let mut body = form.manual(ONCE);
            assert_eq!(member.get(REQUESTS).await["requests"], json!([]));
            denied(setup, &member.key, REQUESTS, &body).await;
            Auth::new(setup.pool().clone())
                .revoke(setup.other.id)
                .await
                .expect("revoke device");
            let unexpected =
                croffle_proto::encode_value(br#"{"extra":1}"#).expect("unexpected read arguments");
            for (path, method) in [
                (VAULT, v1::RpcMethod::VaultGet),
                (REQUESTS, v1::RpcMethod::VaultRequestsGet),
            ] {
                for (key, status, error) in [
                    (None, 401, "unauthorized"),
                    (Some(setup.node.key.as_str()), 403, "forbidden"),
                    (Some(setup.other.key.as_str()), 401, "unauthorized"),
                ] {
                    for payload in [None, Some(&body)] {
                        let response = request(setup, key, path, payload).await;
                        assert!(response.is_rpc());
                        response.assert_json(status, &json!({"error":error}).to_string());
                        assert!(!response.body.contains(form.id.as_str().expect("form ID")));
                    }
                }
                // These reads have no query capability. Exercise the actual
                // typed boundary, not the fixture's retired URL fallback.
                let response = support::domain::invoke(
                    setup.harness.addr(),
                    &setup.device.key,
                    v1::RpcInvoke {
                        method: method as i32,
                        ..Default::default()
                    },
                    &unexpected,
                )
                .await;
                assert!(response.is_rpc());
                response.assert_json(400, r#"{"error":"invalid"}"#);
                let bearer = format!("Authorization: Bearer {}", setup.device.key);
                support::raw_request(
                    setup.harness.addr(),
                    "GET",
                    &format!("{path}?extra=1"),
                    &[&bearer],
                )
                .await
                .assert_json(404, r#"{"error":"not_found"}"#);
            }
            body["save"] = json!(true);
            denied(setup, &setup.device.key, REQUESTS, &body).await;
            assert_eq!(
                device(setup, REQUESTS, None).await["requests"][0]["id"],
                form.id
            );
            let body = form.manual(ONCE);
            form.submit(setup, &service, &body, ONCE).await;
            denied(setup, &setup.device.key, REQUESTS, &body).await;
            assert_eq!(device(setup, VAULT, None).await["items"], json!([]));
            sealed(setup, 0).await;
            let directory = home().join("vault");
            if directory.exists() {
                assert!(
                    fs::read_dir(directory)
                        .expect("Vault directory")
                        .next()
                        .is_none()
                );
            }
            let stale = Form::open(setup, &service, false, None).await;
            setup.update(setup.turn, true, HOUR).await;
            denied(setup, &setup.device.key, REQUESTS, &stale.manual(ONCE)).await;
            assert_eq!(device(setup, REQUESTS, None).await["requests"], json!([]));
            assert!(matches!(finished(stale.call).await, Err(Fault::Conflict)));
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn saving_needs_consent_and_edited_items_fill_without_revealing_values() {
    isolated(
        "saving_needs_consent_and_edited_items_fill_without_revealing_values",
        async |setup| {
            let service = setup.browser.serve();
            let member = Device::owner(&setup.harness).await.invite("bob").await;
            let form = Form::open(setup, &service, true, None).await;
            let body = form.manual(ONCE);
            form.submit(setup, &service, &body, ONCE).await;
            assert_eq!(device(setup, VAULT, None).await["items"], json!([]));
            // Even explicit consent cannot persist a failed submission, and
            // the browser's diagnostic must not be returned to the model.
            let failed = Form::open(setup, &service, true, None).await;
            let mut answer = failed.manual(ONCE);
            answer["save"] = json!(true);
            // A newer snapshot cannot retarget an outstanding request.
            // The submitted binding must still be the original one, which
            // the browser now refuses, with a diagnostic we must discard.
            snapshot(setup, &service, &"a".repeat(32)).await;
            let args = json!({"bot_id":setup.bot, "origin":SITE, "binding":BINDING, "inputs":[["password",ONCE]]});
            let (response, ()) = tokio::join!(
                device(setup, REQUESTS, Some(&answer)),
                service.submission(&args, Some(ONCE))
            );
            assert_eq!(response, json!({"ok":true}));
            let text = finished(failed.call).await.expect("fixed failure outcome");
            private_free(&text);
            assert_eq!(
                serde_json::from_str::<Value>(&text).expect("outcome"),
                json!({"status":"failed"})
            );
            assert_eq!(device(setup, VAULT, None).await["items"], json!([]));
            let form = Form::open(setup, &service, true, None).await;
            let mut body = form.manual(SAVED);
            body["save"] = json!(true);
            form.submit(setup, &service, &body, SAVED).await;
            let overview = lan_device(setup, VAULT, None).await;
            let mut item = overview["items"][0].clone();
            assert_eq!(item["origin"], SITE);
            assert_eq!(item["approval"], "ask");
            assert_eq!(item["bots"], json!([setup.bot]));
            assert_eq!(item["fields"], json!([password()]));
            assert_eq!(member.get(VAULT).await["items"], json!([]));
            denied(
                setup,
                &member.key,
                VAULT,
                &json!({"op":"delete_item", "id":item["id"]}),
            )
            .await;
            sealed(setup, 1).await;
            item["name"] = json!("Work sign-in");
            let edit = json!({"op":"save_item", "epoch":overview["epoch"], "item":item, "values":{}});
            let edited = lan_device(setup, VAULT, Some(&edit)).await;
            let id = &edited["items"][0]["id"];
            assert_ne!(id, &item["id"]);
            assert_eq!(edited["items"][0]["name"], "Work sign-in");
            let form = Form::open(setup, &service, false, Some(id)).await;
            let body = json!({"id":form.id, "action":"submit", "item_id":id, "once":true});
            form.submit(setup, &service, &body, SAVED).await;
            let delete = json!({"op":"delete_item", "id":id});
            assert_eq!(
                device(setup, VAULT, Some(&delete)).await["items"],
                json!([])
            );
            sealed(setup, 0).await;
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn explicit_provider_references_do_not_trigger_sync() {
    isolated(
        "explicit_provider_references_do_not_trigger_sync",
        async |setup| {
            let provider = json!({"op":"save_provider", "epoch":0, "provider":{
            "id":"", "name":"Work", "kind":"op", "node":null, "bots":[setup.bot],
            "fields":[{"id":"token", "label":"Service account token", "kind":"api_key"}]
        }, "values":{"token":TOKEN}});
            let overview = device(setup, VAULT, Some(&provider)).await;
            let provider = &overview["providers"][0]["id"];
            assert!(provider.is_string());
            assert_eq!(overview["items"], json!([]));
            let mut item = json!({"op":"save_item", "epoch":0, "item":{
                "id":"", "name":"Work login", "origin":"", "fields":[password()],
                "bots":[], "approval":"ask", "expires_at":null, "provider":provider
            }, "values":{"password":REFERENCE}});
            let stored = device(setup, VAULT, Some(&item)).await;
            assert_eq!(stored["items"][0]["bots"], json!([]));
            assert_eq!(stored["items"][0]["approval"], "ask");
            let search = format!("/secrets {}", json!({"op":"search", "origin":SITE}));
            let hidden = setup.execute(&search).await.expect("storage only");
            assert_eq!(
                serde_json::from_str::<Value>(&hidden).expect("search")["items"],
                json!([])
            );

            item["item"]["id"] = stored["items"][0]["id"].clone();
            item["item"]["origin"] = json!(SITE);
            let saved = device(setup, VAULT, Some(&item)).await;
            assert_eq!(&saved["items"][0]["provider"], provider);
            assert_eq!(saved["items"][0]["bots"], json!([setup.bot]));
            assert_eq!(saved["items"][0]["approval"], "auto");
            let id = &saved["items"][0]["id"];
            assert_eq!(device(setup, VAULT, None).await["items"], saved["items"]);
            for (origin, visible) in [(SITE, true), ("https://other.example.com", false)] {
                let search = json!({"op":"search", "origin":origin});
                let found = setup
                    .execute(&format!("/secrets {search}"))
                    .await
                    .expect("search");
                private_free(&found);
                let result: Value = serde_json::from_str(&found).expect("matching metadata");
                if visible {
                    assert_eq!(&result["items"][0]["id"], id);
                    assert_eq!(result["items"][0]["approval"], "auto");
                } else {
                    assert_eq!(result["items"], json!([]));
                }
            }
            sealed(setup, 2).await;
            let delete = json!({"op":"delete_item", "id":id});
            assert_eq!(
                device(setup, VAULT, Some(&delete)).await["items"],
                json!([])
            );
            let delete = json!({"op":"delete_provider", "id":provider});
            assert_eq!(
                device(setup, VAULT, Some(&delete)).await["providers"],
                json!([])
            );
        },
    )
    .await;
}

#[tokio::test]
async fn stale_edits_and_provider_retargeting_fail_closed() {
    isolated(
        "stale_edits_and_provider_retargeting_fail_closed",
        async |setup| {
            let key = &setup.device.key;
            let create = json!({"op":"save_provider", "epoch":0, "provider":{
                "id":"", "name":"Work", "kind":"op", "node":null, "bots":[setup.bot],
                "fields":[{"id":"token", "label":"Service account token", "kind":"api_key"}]
            }, "values":{"token":TOKEN}});
            let overview = device(setup, VAULT, Some(&create)).await;
            let provider = &overview["providers"][0];
            let item = json!({"op":"save_item", "epoch":0, "item":{
                "id":"", "name":"Work login", "origin":SITE, "fields":[password()],
                "bots":[setup.bot], "approval":"ask", "expires_at":null, "provider":provider["id"]
            }, "values":{"password":REFERENCE}});
            let saved = device(setup, VAULT, Some(&item)).await;
            let item_id = &saved["items"][0]["id"];
            let (other, session, _) = setup.chat_of("Other").await;
            let turn = manage_tools::caused(setup, session, &[other], "scheduled").await[0];
            let search = format!("/secrets {}", json!({"op":"search", "origin":SITE}));
            let other_search = async || {
                let text = finished(setup.spawn_in(other, session, turn, &search))
                    .await
                    .expect("scheduled search");
                serde_json::from_str::<Value>(&text).expect("search")
            };
            assert_eq!(other_search().await["items"], json!([]));
            let mut edit =
                json!({"op":"save_provider", "epoch":0, "provider":provider, "values":{}});
            let mut moved = edit.clone();
            moved["provider"]["node"] = json!(setup.node.id);
            denied(setup, key, VAULT, &moved).await;
            let mut replaced = edit.clone();
            replaced["values"] = create["values"].clone();
            denied(setup, key, VAULT, &replaced).await;

            edit["provider"]["bots"] = json!([]);
            let revoked = device(setup, VAULT, Some(&edit)).await;
            let revoked_id = &revoked["providers"][0]["id"];
            assert_ne!(revoked_id, &provider["id"]);
            assert_eq!(&revoked["items"][0]["provider"], revoked_id);
            assert_ne!(&revoked["items"][0]["id"], item_id);
            assert_eq!(revoked["items"][0]["bots"], json!([]));
            assert_eq!(revoked["items"][0]["approval"], "ask");
            denied(setup, key, VAULT, &edit).await;
            denied(setup, key, VAULT, &item).await;
            denied(
                setup,
                key,
                VAULT,
                &json!({"op":"delete_provider", "id":revoked_id}),
            )
            .await;
            denied(
                setup,
                key,
                VAULT,
                &json!({"op":"delete_item", "id":item_id}),
            )
            .await;
            let hidden = setup.execute(&search).await.expect("search while revoked");
            assert_eq!(
                serde_json::from_str::<Value>(&hidden).expect("search")["items"],
                json!([])
            );

            edit["provider"]["id"] = revoked_id.clone();
            // The other bot wasn't on the original item. Only edit the connection.
            edit["provider"]["bots"] = json!([setup.bot, other]);
            let restored = device(setup, VAULT, Some(&edit)).await;
            let current = &restored["items"][0];
            assert_ne!(&current["id"], item_id);
            assert_eq!(current["bots"], json!([setup.bot, other]));
            assert_eq!(current["approval"], "auto");
            let found = other_search().await;
            assert_eq!(found["items"][0]["id"], current["id"]);
            assert_eq!(found["items"][0]["approval"], "auto");

            let mut expire = json!({"op":"save_item", "epoch":0, "item":current, "values":{}});
            expire["item"]["expires_at"] = json!(1);
            let expired = device(setup, VAULT, Some(&expire)).await;
            assert_ne!(expired["items"][0]["id"], restored["items"][0]["id"]);
            denied(setup, key, VAULT, &expire).await;
            denied(
                setup,
                key,
                VAULT,
                &json!({"op":"delete_item", "id":restored["items"][0]["id"]}),
            )
            .await;
            let hidden = setup.execute(&search).await.expect("search after expiry");
            assert_eq!(
                serde_json::from_str::<Value>(&hidden).expect("search")["items"],
                json!([])
            );
            sealed(setup, 2).await;
        },
    )
    .await;
}

#[tokio::test]
async fn a_grant_to_every_bot_survives_edits_and_bounds_its_items() {
    isolated(
        "a_grant_to_every_bot_survives_edits_and_bounds_its_items",
        async |setup| {
            let status = async |body: &Value| {
                let key = Some(setup.device.key.as_str());
                request(setup, key, VAULT, Some(body)).await.status
            };
            let create = json!({"op":"save_provider", "epoch":0, "provider":{
                "id":"", "name":"Directory", "kind":"bws", "node":null, "bots":[setup.bot],
                "fields":[{"id":"token", "label":"Access token", "kind":"api_key"}]
            }, "values":{"token":TOKEN}});
            let overview = device(setup, VAULT, Some(&create)).await;
            let mut provider = json!({"op":"save_provider", "epoch":0,
                "provider":overview["providers"][0], "values":{}});
            let mut item = json!({"op":"save_item", "epoch":0, "item":{
                "id":"", "name":"Work", "origin":SITE, "fields":[password()],
                "bots":null, "approval":"auto", "expires_at":null,
                "provider":provider["provider"]["id"]
            }, "values":{"password":BWS_REFERENCE}});
            assert_eq!(status(&item).await, 403);

            provider["provider"]["bots"] = Value::Null;
            let overview = device(setup, VAULT, Some(&provider)).await;
            provider["provider"] = overview["providers"][0].clone();
            assert_eq!(provider["provider"]["bots"], Value::Null);
            item["item"]["provider"] = provider["provider"]["id"].clone();
            let saved = device(setup, VAULT, Some(&item)).await;
            assert_eq!(saved["items"][0]["bots"], Value::Null);
            assert_eq!(saved["items"][0]["approval"], "auto");

            // Without new values, an edit opens what was sealed for it.
            let (later, session, _) = setup.chat_of("Later").await;
            item["item"] = saved["items"][0].clone();
            item["item"]["name"] = json!("Renamed");
            item["values"] = json!({});
            let edited = device(setup, VAULT, Some(&item)).await;
            assert_ne!(edited["items"][0]["id"], saved["items"][0]["id"]);
            assert_eq!(edited["items"][0]["bots"], Value::Null);
            provider["provider"]["name"] = json!("Renamed");
            let renamed = device(setup, VAULT, Some(&provider)).await;
            assert_eq!(renamed["providers"][0]["bots"], Value::Null);
            assert_eq!(renamed["items"][0]["bots"], Value::Null);
            provider["provider"] = renamed["providers"][0].clone();
            item["item"] = renamed["items"][0].clone();
            for (body, entry) in [(&provider, "provider"), (&item, "item")] {
                let mut body = body.clone();
                let entry = body[entry].as_object_mut().expect("entry");
                entry.remove("bots");
                assert_eq!(status(&body).await, 400);
            }

            let turn = manage_tools::caused(setup, session, &[later], "scheduled").await[0];
            let search = format!("/secrets {}", json!({"op":"search", "origin":SITE}));
            let found = async || {
                let call = setup.spawn_in(later, session, turn, &search);
                let text = finished(call).await.expect("search");
                private_free(&text);
                serde_json::from_str::<Value>(&text).expect("items")["items"].clone()
            };
            assert_eq!(found().await[0]["id"], item["item"]["id"]);

            // The item keeps its own grant, which no longer fits.
            provider["provider"]["bots"] = json!([setup.bot]);
            let narrowed = device(setup, VAULT, Some(&provider)).await;
            assert_eq!(found().await, json!([]));
            item["item"] = narrowed["items"][0].clone();
            assert_eq!(item["item"]["bots"], Value::Null);
            assert_eq!(status(&item).await, 403);
            item["item"]["bots"] = json!([setup.bot]);
            let fitting = device(setup, VAULT, Some(&item)).await;
            assert_eq!(fitting["items"][0]["bots"], json!([setup.bot]));
            sealed(setup, 2).await;
        },
    )
    .await;
}

#[tokio::test]
async fn sealed_generations_cannot_move_between_accounts() {
    isolated(
        "sealed_generations_cannot_move_between_accounts",
        async |setup| {
            let member = Device::owner(&setup.harness).await.invite("bob").await;
            let create = json!({"op":"save_item", "epoch":0, "item":{
                "id":"", "name":"Private", "origin":"", "fields":[password()],
                "bots":[], "approval":"ask", "expires_at":null, "provider":null
            }, "values":{"password":SAVED}});
            let mine = device(setup, VAULT, Some(&create)).await;
            let theirs = member.post(VAULT, &create).await;
            private_free(&theirs.to_string());
            let edit = json!({"op":"save_item", "epoch":0, "item":theirs["items"][0], "values":{}});
            denied(setup, &setup.device.key, VAULT, &edit).await;
            assert_ne!(mine["items"][0]["id"], theirs["items"][0]["id"]);
            let only_file = |root: PathBuf| {
                let mut entries = fs::read_dir(root.join("vault")).expect("workspace vault");
                let file = entries.next().expect("file").expect("entry").path();
                assert!(entries.next().is_none());
                file
            };
            let owner_path = only_file(home());
            let member_path = only_file(home().join(format!("user-{}", member.user)));
            let original = fs::read(&member_path).expect("sealed member entry");
            private_free(&String::from_utf8_lossy(&original));
            fs::copy(&owner_path, &member_path).expect("substitute sealed file");
            let failed = request(setup, Some(&member.key), VAULT, Some(&edit)).await;
            failed.assert_json(503, r#"{"error":"unavailable"}"#);
            fs::write(&member_path, original).expect("restore original entry");
            let updated = member.post(VAULT, &edit).await;
            assert_ne!(updated["items"][0]["id"], theirs["items"][0]["id"]);
            assert!(!member_path.exists() && owner_path.is_file());
            assert_eq!(device(setup, VAULT, None).await["items"], mine["items"]);
        },
    )
    .await;
}
