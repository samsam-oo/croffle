//! `/secrets {"op":"login"}`: the engine finds, fills and submits each step
//! of a sign-in itself, but every step is an ordinary secure request.

use super::super::manage_tools::caused;
use super::flow::{save, uses};
use super::*;

pub(super) const LOGIN: &str = r#"/secrets {"op":"login"}"#;
const OTHER: &str = "https://other.example.com";
/// The page around a sign-in frame.
const AROUND: &str = "https://www.example.org";

pub(super) fn username(target: u8) -> Value {
    json!({"target":format!("@fill:{target}"), "type":"text", "name":"login", "role":"username"})
}

pub(super) fn secret(target: u8) -> Value {
    json!({"target":format!("@fill:{target}"), "type":"password", "name":"password",
        "role":"password"})
}

/// Answers the engine's snapshot with a page of `origin`, whose service can
/// submit what it fills.
pub(super) async fn show(service: &BrowserService, origin: &str, direct: &[Value]) {
    let header = json!({"binding":BINDING, "origin":origin, "targets":[], "direct":direct,
        "submit":true});
    show_text(
        service,
        &format!("Croffle-private-form/1 {header}\nurl: {origin}"),
    )
    .await;
}

pub(super) async fn show_text(service: &BrowserService, text: &str) {
    let call = service.next().await;
    assert_eq!(call.action, json!({"type":"snapshot"}));
    call.answer(text, false, &[]).await;
}

pub(super) async fn waited(service: &BrowserService) {
    let call = service.next().await;
    assert_eq!(call.action["type"], "wait");
    call.answer(r#"{"ok":true}"#, false, &[]).await;
}

/// The one open card.
async fn opened(setup: &Setup) -> Value {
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
    .expect("card in time")
}

/// The one open card, with what it asks for and whether it will submit.
async fn card(setup: &Setup, fields: &[&str], submits: bool) -> Value {
    let card = opened(setup).await;
    assert_eq!(card["title"], "Sign in to signin.example.com");
    assert_eq!(card["origin"], SITE);
    assert_eq!(card["direct"], true);
    assert_eq!(card["allow_save"], false);
    assert_eq!(card.get("submits").is_some(), submits);
    let ids: Vec<_> = card["fields"]
        .as_array()
        .expect("fields")
        .iter()
        .map(|field| field["id"].as_str().expect("field ID"))
        .collect();
    assert_eq!(ids, fields);
    card
}

pub(super) fn filled_in(inputs: &Value, setup: &Setup, submit: bool) -> Value {
    let mut args = json!({"bot_id":setup.bot, "origin":SITE, "binding":BINDING, "inputs":inputs});
    if submit {
        args["submit"] = json!(true);
    }
    args
}

/// The user enters `value` on the open card and the browser submits it.
async fn enter(setup: &Setup, service: &BrowserService, id: &str, value: &str) {
    let card = card(setup, &[id], true).await;
    let body = json!({"id":card["id"], "action":"submit", "values":{id:value}, "direct":true,
        "submits":true});
    let args = filled_in(&json!([["@fill:1", value]]), setup, true);
    tokio::join!(
        device(setup, REQUESTS, Some(&body)),
        service.submitted(&args, "submitted")
    );
}

/// The status of a finished call, and the page after it.
pub(super) async fn ended(call: JoinHandle<Result<String, Fault>>) -> (String, String) {
    let text = finished(call).await.expect("an answer");
    private_free(&text);
    assert!(!text.contains(BINDING));
    let (answer, page) = text.split_once("\n\n").unwrap_or((&text, ""));
    let answer: Value = serde_json::from_str(answer).expect("JSON answer");
    let fields = answer.as_object().expect("an object");
    assert_eq!(fields.len(), 2);
    assert!(fields["next"].as_str().is_some_and(|next| !next.is_empty()));
    (
        fields["status"].as_str().expect("status").to_owned(),
        page.to_owned(),
    )
}

#[tokio::test]
async fn signs_in_step_by_step_with_a_decision_for_each() {
    isolated(
        "login::signs_in_step_by_step_with_a_decision_for_each",
        async |setup| {
            let service = setup.browser.serve();
            let call = setup.spawn(setup.turn, LOGIN);
            show(&service, SITE, &[username(1)]).await;
            enter(setup, &service, "username", "example").await;
            // Nothing yet, so the page gets another look.
            waited(&service).await;
            show_text(&service, &format!("url: {SITE}")).await;
            waited(&service).await;
            show(&service, SITE, &[secret(1)]).await;
            enter(setup, &service, "password", ONCE).await;
            waited(&service).await;
            show_text(&service, &format!("url: {SITE}\n\n@e1 Welcome")).await;
            let (status, page) = ended(call).await;
            assert_eq!(status, "advanced");
            assert!(page.contains("@e1 Welcome"), "{page}");
            assert_eq!(
                uses(setup).await,
                [
                    (false, "submitted".to_owned()),
                    (false, "submitted".to_owned())
                ]
            );
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn an_automatic_login_fills_both_fields_of_a_page_at_once() {
    isolated(
        "login::an_automatic_login_fills_both_fields_of_a_page_at_once",
        async |setup| {
            let service = setup.browser.serve();
            save(setup, "Work", &[setup.bot], "auto", true).await;
            let call = setup.spawn(setup.turn, LOGIN);
            // Neither a search box nor a field of unclear use is in the way.
            let search = json!({"target":"@fill:3", "type":"search"});
            show(&service, SITE, &[username(1), secret(2), search]).await;
            let inputs = json!([["@fill:1", "example"], ["@fill:2", SAVED]]);
            let args = filled_in(&inputs, setup, true);
            service.submitted(&args, "submitted").await;
            waited(&service).await;
            show_text(&service, &format!("url: {SITE}")).await;
            assert_eq!(ended(call).await.0, "advanced");
            assert_eq!(uses(setup).await, [(true, "submitted".to_owned())]);
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn a_password_asked_for_again_is_never_sent_twice() {
    isolated(
        "login::a_password_asked_for_again_is_never_sent_twice",
        async |setup| {
            let service = setup.browser.serve();
            save(setup, "Work", &[setup.bot], "auto", false).await;
            let call = setup.spawn(setup.turn, LOGIN);
            show(&service, SITE, &[secret(1)]).await;
            let args = filled_in(&json!([["@fill:1", SAVED]]), setup, true);
            service.submitted(&args, "submitted").await;
            for _ in 0..3 {
                waited(&service).await;
                show(&service, SITE, &[secret(1)]).await;
            }
            assert_eq!(ended(call).await.0, "rejected");
            assert_eq!(uses(setup).await, [(true, "submitted".to_owned())]);
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn a_change_of_site_ends_the_call_with_nothing_sent_there() {
    isolated(
        "login::a_change_of_site_ends_the_call_with_nothing_sent_there",
        async |setup| {
            let service = setup.browser.serve();
            let call = setup.spawn(setup.turn, LOGIN);
            show(&service, SITE, &[username(1)]).await;
            enter(setup, &service, "username", "example").await;
            waited(&service).await;
            show(&service, OTHER, &[secret(1)]).await;
            let (status, page) = ended(call).await;
            assert_eq!(status, "moved");
            assert!(page.contains(OTHER), "{page}");
            assert_eq!(device(setup, REQUESTS, None).await["requests"], json!([]));
            assert_eq!(uses(setup).await, [(false, "submitted".to_owned())]);
            service.idle().await;
        },
    )
    .await;
}

/// Answers the engine's snapshot with the page [`AROUND`] and `direct` in a
/// frame of `origin`.
async fn show_frame(service: &BrowserService, origin: &str, direct: &[Value]) {
    let header = json!({"binding":BINDING, "origin":origin, "targets":[], "direct":direct,
        "submit":true});
    let page = format!("Croffle-private-form/1 {header}\nurl: {AROUND}/account");
    show_text(service, &page).await;
}

#[tokio::test]
async fn signs_in_in_a_frame_with_the_login_of_its_site() {
    isolated(
        "login::signs_in_in_a_frame_with_the_login_of_its_site",
        async |setup| {
            let service = setup.browser.serve();
            save(setup, "Work", &[setup.bot], "auto", true).await;
            let call = setup.spawn(setup.turn, LOGIN);
            show_frame(&service, SITE, &[username(1)]).await;
            let args = filled_in(&json!([["@fill:1", "example"]]), setup, true);
            service.submitted(&args, "submitted").await;
            // The frame is gone for a moment while the page stays.
            waited(&service).await;
            show_text(&service, &format!("url: {AROUND}/account")).await;
            waited(&service).await;
            show_frame(&service, SITE, &[secret(1)]).await;
            let args = filled_in(&json!([["@fill:1", SAVED]]), setup, true);
            service.submitted(&args, "submitted").await;
            waited(&service).await;
            show_text(&service, &format!("url: {AROUND}/account\n\n@e1 Welcome")).await;
            let (status, page) = ended(call).await;
            assert_eq!(status, "advanced");
            assert!(page.contains("@e1 Welcome"), "{page}");
            let step = (true, "submitted".to_owned());
            assert_eq!(uses(setup).await, [step.clone(), step]);
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn a_frame_gets_no_login_of_the_page_around_it() {
    isolated(
        "login::a_frame_gets_no_login_of_the_page_around_it",
        async |setup| {
            let service = setup.browser.serve();
            save(setup, "Work", &[setup.bot], "auto", false).await;
            let call = setup.spawn(setup.turn, LOGIN);
            let header = json!({"binding":BINDING, "origin":OTHER, "targets":[],
                "direct":[secret(1)], "submit":true});
            let page = format!("Croffle-private-form/1 {header}\nurl: {SITE}");
            show_text(&service, &page).await;
            let card = opened(setup).await;
            assert_eq!(
                card["title"],
                "Sign in to other.example.com on signin.example.com"
            );
            assert_eq!(card["origin"], OTHER);
            assert_eq!(card["items"], json!([]));
            let cancel = json!({"action":"cancel", "id":card["id"]});
            device(setup, REQUESTS, Some(&cancel)).await;
            assert_eq!(ended(call).await.0, "cancelled");
            assert!(uses(setup).await.is_empty());
            service.idle().await;
        },
    )
    .await;
}

/// Neither an older browser service nor a user who was not told that the
/// browser also submits leads to a submission.
#[tokio::test]
async fn submits_only_what_the_service_offers_and_the_user_was_told() {
    isolated(
        "login::submits_only_what_the_service_offers_and_the_user_was_told",
        async |setup| {
            let service = setup.browser.serve();
            for offered in [false, true] {
                let call = setup.spawn(setup.turn, LOGIN);
                let mut header = json!({"binding":BINDING, "origin":SITE, "targets":[],
                    "direct":[secret(1)]});
                if offered {
                    header["submit"] = json!(true);
                }
                let page = format!("Croffle-private-form/1 {header}\nurl: {SITE}");
                show_text(&service, &page).await;
                let card = card(setup, &["password"], offered).await;
                let mut body = json!({"id":card["id"], "action":"submit",
                    "values":{"password":ONCE}, "direct":true});
                body["submits"] = json!(!offered);
                denied(setup, &setup.device.key, REQUESTS, &body).await;
                body.as_object_mut().expect("decision").remove("submits");
                let args = filled_in(&json!([["@fill:1", ONCE]]), setup, false);
                tokio::join!(
                    device(setup, REQUESTS, Some(&body)),
                    service.submission(&args, None)
                );
                show_text(&service, &format!("url: {SITE}\n\n@e1 Next")).await;
                let (status, page) = ended(call).await;
                assert_eq!(status, "filled");
                assert!(page.contains("@e1 Next"), "{page}");
            }
            // A service that found nothing safe to submit says so.
            let call = setup.spawn(setup.turn, LOGIN);
            show(&service, SITE, &[secret(1)]).await;
            let card = card(setup, &["password"], true).await;
            let body = json!({"id":card["id"], "action":"submit", "values":{"password":ONCE},
                "direct":true, "submits":true});
            let args = filled_in(&json!([["@fill:1", ONCE]]), setup, true);
            tokio::join!(
                device(setup, REQUESTS, Some(&body)),
                service.submitted(&args, "filled")
            );
            show_text(&service, &format!("url: {SITE}")).await;
            assert_eq!(ended(call).await.0, "filled");
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn a_cancelled_step_ends_the_whole_sign_in() {
    isolated(
        "login::a_cancelled_step_ends_the_whole_sign_in",
        async |setup| {
            let service = setup.browser.serve();
            // Not even a sole automatic login is the account the bot proposes.
            save(setup, "Work", &[setup.bot], "auto", true).await;
            let login = json!({"op":"login", "account":"alex@example.com"});
            let call = setup.spawn(setup.turn, &format!("/secrets {login}"));
            show(&service, SITE, &[username(1)]).await;
            enter(setup, &service, "login", "example").await;
            waited(&service).await;
            show(&service, SITE, &[username(2), secret(1)]).await;
            // The username stays on the page but is not asked for again.
            let card = card(setup, &["password"], true).await;
            assert_eq!(card["account"], "alex@example.com");
            let cancel = json!({"action":"cancel", "id":card["id"]});
            device(setup, REQUESTS, Some(&cancel)).await;
            let (status, page) = ended(call).await;
            assert_eq!((status.as_str(), page.as_str()), ("cancelled", ""));
            assert_eq!(uses(setup).await, [(false, "submitted".to_owned())]);
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn a_failed_submission_is_not_followed_by_another_look() {
    isolated(
        "login::a_failed_submission_is_not_followed_by_another_look",
        async |setup| {
            let service = setup.browser.serve();
            save(setup, "Work", &[setup.bot], "auto", false).await;
            let call = setup.spawn(setup.turn, LOGIN);
            show(&service, SITE, &[secret(1)]).await;
            let args = filled_in(&json!([["@fill:1", SAVED]]), setup, true);
            service.submission(&args, Some(SAVED)).await;
            let (status, page) = ended(call).await;
            assert_eq!((status.as_str(), page.as_str()), ("failed", ""));
            assert_eq!(uses(setup).await, [(true, "failed".to_owned())]);
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn a_blocked_page_ends_with_what_to_do_and_asks_for_nothing() {
    isolated(
        "login::a_blocked_page_ends_with_what_to_do_and_asks_for_nothing",
        async |setup| {
            let service = setup.browser.serve();
            let call = setup.spawn(setup.turn, LOGIN);
            // The address arrives as it is, whatever it looks like.
            let key = format!("sk-proj-{}", "Ab1".repeat(14));
            let blocked = format!("url: https://accounts.google.com/v3/signin/rejected?x={key}");
            show_text(&service, &blocked).await;
            let text = finished(call).await.expect("an answer");
            let (answer, page) = text.split_once("\n\n").expect("the page");
            let answer: Value = serde_json::from_str(answer).expect("JSON answer");
            assert_eq!(answer["status"], "needs_user");
            let next = answer["next"].as_str().expect("what to do");
            assert!(
                next.starts_with("Sign-in blocked, from Croffle: "),
                "{next}"
            );
            assert!(page.starts_with(&blocked), "{page}");
            assert_eq!(device(setup, REQUESTS, None).await["requests"], json!([]));
            assert!(uses(setup).await.is_empty());
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn an_automatic_turn_uses_an_automatic_login_without_asking() {
    isolated(
        "login::an_automatic_turn_uses_an_automatic_login_without_asking",
        async |setup| {
            let service = setup.browser.serve();
            save(setup, "Work", &[setup.bot], "auto", false).await;
            let args = filled_in(&json!([["@fill:1", SAVED]]), setup, true);
            // From the second on in a profile that the first one protected.
            for cause in AUTOMATIC {
                let turn = caused(setup, setup.session, &[setup.bot], cause).await[0];
                let call = setup.spawn(turn, LOGIN);
                show(&service, SITE, &[secret(1)]).await;
                service.submitted(&args, "submitted").await;
                waited(&service).await;
                show_text(&service, &format!("url: {SITE}")).await;
                assert_eq!(ended(call).await.0, "advanced", "{cause}");
            }
            let used = vec![(true, "submitted".to_owned()); AUTOMATIC.len()];
            assert_eq!(uses(setup).await, used);
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn an_automatic_turn_asks_on_a_card_in_every_chat_that_devices_see() {
    isolated(
        "login::an_automatic_turn_asks_on_a_card_in_every_chat_that_devices_see",
        async |setup| {
            let service = setup.browser.serve();
            save(setup, "Work", &[setup.bot], "ask", false).await;
            let (other, theirs, _) = setup.chat_of("Other").await;
            let chat = async |members: &[i64], connected: bool| -> i64 {
                sqlx::query_scalar(
                    "INSERT INTO croffle.sessions \
                         (bot_id, members, is_primary, title, connected_app) \
                     VALUES ($1, $2, false, 'Chat', $3) RETURNING id",
                )
                .bind(setup.bot)
                .bind(members)
                .bind(connected)
                .fetch_one(setup.pool())
                .await
                .expect("add a chat")
            };
            for (session, cause) in [
                (setup.session, "scheduled"),
                (chat(&[], true).await, "job_done"),
                (chat(&[setup.bot, other], false).await, "report"),
                // A guest there.
                (theirs, "user"),
            ] {
                let turn = caused(setup, session, &[setup.bot], cause).await[0];
                let call = setup.spawn_in(setup.bot, session, turn, LOGIN);
                show(&service, SITE, &[secret(1)]).await;
                let shown = opened(setup).await;
                assert_eq!(shown["session"], session);
                assert_eq!(shown["bot"], setup.bot);
                assert_eq!(shown["items"][0]["approval"], "ask");
                enter(setup, &service, "password", ONCE).await;
                waited(&service).await;
                show_text(&service, &format!("url: {SITE}")).await;
                assert_eq!(ended(call).await.0, "advanced", "{cause}");
            }
            let used = vec![(false, "submitted".to_owned()); 4];
            assert_eq!(uses(setup).await, used);
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn a_login_names_no_target_and_sends_nothing_on_manual() {
    isolated(
        "login::a_login_names_no_target_and_sends_nothing_on_manual",
        async |setup| {
            let service = setup.browser.serve();
            for extra in ["origin", "fields", "item_id"] {
                let mut login = json!({"op":"login"});
                login[extra] = json!(SITE);
                assert_eq!(
                    setup.execute(&format!("/secrets {login}")).await,
                    Err(Fault::Invalid),
                    "{extra}"
                );
            }
            setup.store_approvals(setup.bot, &["computer"]).await;
            for cause in ["user", "scheduled"] {
                let turn = caused(setup, setup.session, &[setup.bot], cause).await[0];
                let manual = finished(setup.spawn(turn, LOGIN)).await;
                let manual = manual.expect("a refusal");
                assert!(manual.starts_with("error: invalid. Nothing was sent."));
                assert!(manual.contains("Manual") && manual.contains("op request"));
            }
            assert!(uses(setup).await.is_empty());
            service.idle().await;
        },
    )
    .await;
}
