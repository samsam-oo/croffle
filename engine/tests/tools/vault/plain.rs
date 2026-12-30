//! `/secrets` `read`: which values of a saved item the bot gets to see, and
//! when. Every other kind is private, also to the item's own provider.

use super::super::manage_tools::caused;
use super::catalog::{self, FIRST_USER};
use super::channel::Answer;
use super::*;

const SEED: &str = "JBSWY3DPEHPK3PXP";
const PAGE: &str = "https://example.com/start";

fn login(setup: &Setup) -> Value {
    json!({"op":"save_item", "epoch":0, "item":{
        "id":"", "name":"Work", "origin":SITE, "fields":[
            {"id":"email", "label":"Email", "kind":"email"},
            password()
        ], "bots":[setup.bot], "approval":"auto", "expires_at":null, "provider":null
    }, "values":{"email":FIRST_USER, "password":SAVED}})
}

/// Saves the item of `body` and answers its ID.
async fn save(setup: &Setup, body: &Value) -> Value {
    let overview = device(setup, VAULT, Some(body)).await;
    let items = overview["items"].as_array().expect("items");
    let item = items
        .iter()
        .find(|item| item["name"] == body["item"]["name"]);
    item.expect("saved item")["id"].clone()
}

fn reading(origin: &str, id: &Value) -> String {
    format!(
        "/secrets {}",
        json!({"op":"read", "origin":origin, "item_id":id})
    )
}

fn email() -> String {
    json!({"fields":[{"id":"email", "label":"Email", "kind":"email", "value":FIRST_USER}]})
        .to_string()
}

/// Outcome, automatic use, and whether it was dispatched, oldest first.
async fn activity(setup: &Setup) -> Vec<(String, bool, bool)> {
    sqlx::query_as(
        "SELECT outcome, automatic, dispatched_at_ms IS NOT NULL \
         FROM croffle.vault_activity WHERE bot = $1 ORDER BY position",
    )
    .bind(setup.bot)
    .fetch_all(setup.pool())
    .await
    .expect("activity")
}

#[tokio::test]
async fn only_emails_text_and_urls_leave_an_item() {
    isolated(
        "plain::only_emails_text_and_urls_leave_an_item",
        async |setup| {
            // Built here, since it has the shape of a real key.
            let key = format!("sk-proj-{}", "Ab1".repeat(14));
            let mut body = login(setup);
            for (id, kind, value) in [
                ("username", "text", "example"),
                ("site", "url", PAGE),
                ("extra", "text", key.as_str()),
                ("recovery", "concealed", ONCE),
                ("otp", "otp", SEED),
                ("api_key", "api_key", "test-only-api-value"),
                ("ssh_key", "ssh_key", "test-only-ssh-value"),
                ("member", "custom", "test-only-custom-value"),
                ("scan", "file", "dGVzdC1vbmx5LWZpbGU="),
            ] {
                let fields = body["item"]["fields"].as_array_mut().expect("fields");
                fields.push(json!({"id":id, "label":id, "kind":kind}));
                body["values"][id] = json!(value);
            }
            let id = save(setup, &body).await;
            let text = setup.execute(&reading(SITE, &id)).await.expect("values");
            private_free(&text);
            assert_eq!(
                serde_json::from_str::<Value>(&text).expect("JSON answer"),
                json!({"fields":[
                    {"id":"email", "label":"Email", "kind":"email", "value":FIRST_USER},
                    {"id":"username", "label":"username", "kind":"text", "value":"example"},
                    {"id":"site", "label":"site", "kind":"url", "value":PAGE},
                    {"id":"extra", "label":"extra", "kind":"text", "withheld":true}
                ]})
            );

            // Recorded without values, and neither an alert nor a chat event.
            assert_eq!(activity(setup).await, [("read".to_owned(), true, false)]);
            let overview = device(setup, VAULT, None).await;
            assert_eq!(overview["activity"][0]["outcome"], "read");
            assert_eq!(overview["activity"][0]["origin"], SITE);
            assert_eq!(device(setup, "/api/inbox", None).await["items"], json!([]));
            let log = setup.log().await;
            let kinds = log.iter().map(|event| event.0.as_str());
            assert!(kinds.eq(["user", "ai_started"]));

            // Without such a field nothing is read.
            body["item"]["name"] = json!("Password only");
            body["item"]["fields"] = json!([password()]);
            body["values"] = json!({"password":SAVED});
            let id = save(setup, &body).await;
            assert_eq!(
                setup.execute(&reading(SITE, &id)).await,
                Ok(json!({"fields":[]}).to_string())
            );
            assert_eq!(activity(setup).await.len(), 1);
            sealed(setup, 2).await;
        },
    )
    .await;
}

#[tokio::test]
async fn security_notices_follow_actual_reads_and_toggles_without_replaying_old_uses() {
    isolated(
        "plain::security_notices_follow_actual_reads_and_toggles_without_replaying_old_uses",
        async |setup| {
            let path = "/api/notifications/security";
            let inbox = "/api/inbox";
            let preview = "/api/notifications/preview";
            assert_eq!(device(setup, path, None).await, json!({"enabled":false}));
            let id = save(setup, &login(setup)).await;
            assert_eq!(setup.execute(&reading(SITE, &id)).await, Ok(email()));
            assert_eq!(device(setup, inbox, None).await["items"], json!([]));
            let initial = request(setup, Some(&setup.device.key), inbox, None).await;
            let condition = format!("If-None-Match: {}", initial.header("etag").expect("etag"));
            device(setup, path, Some(&json!({"enabled":true}))).await;
            let bearer = format!("Authorization: Bearer {}", setup.device.key);
            let changed =
                support::request(setup.harness.addr(), "GET", inbox, &[&bearer, &condition]).await;
            changed.assert_json(200, r#"{"items":[]}"#);
            assert_eq!(setup.execute(&reading(SITE, &id)).await, Ok(email()));
            let feed = device(setup, inbox, None).await;
            let item = &feed["items"][0];
            assert_eq!(feed["items"].as_array().expect("items").len(), 1);
            assert_eq!(item["kind"], "vault");
            assert_eq!(item["title"], "A bot read saved values");
            assert_eq!(item["unread"], 1);
            assert_eq!(item["session"], Value::Null);
            assert!(!feed.to_string().contains(FIRST_USER));
            assert!(!feed.to_string().contains(SITE));
            let query = json!({"item":item["id"]});
            assert_eq!(
                request(setup, Some(&setup.device.key), preview, Some(&query))
                    .await
                    .status,
                200
            );
            let before = request(setup, Some(&setup.device.key), inbox, None).await;
            let condition = format!("If-None-Match: {}", before.header("etag").expect("etag"));
            device(setup, path, Some(&json!({"enabled":true}))).await;
            assert_eq!(
                request(setup, Some(&setup.device.key), preview, Some(&query))
                    .await
                    .status,
                200
            );
            assert_eq!(
                support::request(setup.harness.addr(), "GET", inbox, &[&bearer, &condition])
                    .await
                    .status,
                304
            );
            device(setup, inbox, Some(&json!({"read":[item["id"]]}))).await;
            let read = request(setup, Some(&setup.device.key), inbox, None).await;
            let condition = format!("If-None-Match: {}", read.header("etag").expect("etag"));
            device(setup, path, Some(&json!({"enabled":false}))).await;
            support::request(setup.harness.addr(), "GET", inbox, &[&bearer, &condition])
                .await
                .assert_json(200, r#"{"items":[]}"#);
            assert_eq!(
                request(setup, Some(&setup.device.key), preview, Some(&query))
                    .await
                    .status,
                400
            );
            assert_eq!(setup.execute(&reading(SITE, &id)).await, Ok(email()));
            device(setup, path, Some(&json!({"enabled":true}))).await;
            let restored = device(setup, inbox, None).await;
            assert_eq!(restored["items"].as_array().expect("items").len(), 1);
            assert_eq!(restored["items"][0]["id"], item["id"]);
            assert_eq!(restored["items"][0]["read"], true);
            assert_eq!(restored["items"][0]["unread"], 0);
            assert_eq!(
                request(setup, Some(&setup.device.key), preview, Some(&query))
                    .await
                    .status,
                400
            );
            let activity = device(setup, VAULT, None).await;
            assert_eq!(activity["activity"].as_array().expect("audit").len(), 3);
            assert!(
                activity["activity"]
                    .as_array()
                    .expect("audit")
                    .iter()
                    .all(|entry| entry["outcome"] == "read")
            );

            // The choice does not hide failed turns or their pending counts.
            setup
                .events
                .append(
                    setup.device.id,
                    v1::Event {
                        kind: "ai_failed".into(),
                        text: "limited".into(),
                        session_id: setup.session,
                        bot_id: setup.bot,
                        ..Default::default()
                    },
                )
                .await
                .expect("failed turn");
            device(setup, path, Some(&json!({"enabled":false}))).await;
            let feed = device(setup, inbox, None).await;
            assert!(
                feed["items"]
                    .as_array()
                    .expect("items")
                    .iter()
                    .any(|item| item["kind"] == "failure" && item["pending"] == true)
            );
        },
    )
    .await;
}

#[tokio::test]
async fn reading_needs_an_automatic_grant_for_this_bot_and_site() {
    isolated(
        "plain::reading_needs_an_automatic_grant_for_this_bot_and_site",
        async |setup| {
            let (other, ..) = setup.chat_of("Other").await;
            let id = save(setup, &login(setup)).await;
            let refused = async |action: &str, why: &str| {
                let answer = setup.execute(action).await;
                assert_eq!(answer, Err(Fault::Forbidden), "{why}");
            };
            for (field, value) in [
                ("approval", json!("ask")),
                ("bots", json!([other])),
                ("expires_at", json!(1)),
                ("origin", json!("https://other.example.com")),
            ] {
                let mut body = login(setup);
                body["item"]["name"] = json!(field);
                body["item"][field] = value;
                let id = save(setup, &body).await;
                refused(&reading(SITE, &id), field).await;
            }
            for origin in ["https://example.com", "https://signin.example.com:8443"] {
                refused(&reading(origin, &id), origin).await;
            }
            assert_eq!(
                setup.execute(&reading(&format!("{SITE}/"), &id)).await,
                Err(Fault::Invalid)
            );
            setup.store_approvals(setup.bot, &["computer"]).await;
            refused(&reading(SITE, &id), "Manual").await;
            setup.store_approvals(setup.bot, &[]).await;
            let denied = activity(setup).await;
            assert_eq!(denied, vec![("denied".to_owned(), false, false); 7]);

            // Any turn may, in a channel's conversation too.
            assert_eq!(setup.execute(&reading(SITE, &id)).await, Ok(email()));
            let answer = Answer::start(setup).await;
            assert_eq!(answer.run(&reading(SITE, &id)).await, Ok(email()));
            for cause in ["assignment", "scheduled"] {
                let turn = caused(setup, setup.session, &[setup.bot], cause).await[0];
                let call = setup.spawn(turn, &reading(SITE, &id));
                assert_eq!(finished(call).await, Ok(email()), "{cause}");
            }

            device(setup, VAULT, Some(&json!({"op":"lock"}))).await;
            let turn = caused(setup, setup.session, &[setup.bot], "scheduled").await[0];
            let locked = finished(setup.spawn(turn, &reading(SITE, &id))).await;
            assert_eq!(locked, Err(Fault::Forbidden));
        },
    )
    .await;
}

#[tokio::test]
async fn an_item_for_every_bot_serves_one_created_later_until_it_is_deleted() {
    isolated(
        "plain::an_item_for_every_bot_serves_one_created_later_until_it_is_deleted",
        async |setup| {
            let mut body = login(setup);
            body["item"]["bots"] = Value::Null;
            let id = save(setup, &body).await;
            let (later, session, _) = setup.chat_of("Later").await;
            let turn = caused(setup, session, &[later], "scheduled").await[0];
            let read =
                async || finished(setup.spawn_in(later, session, turn, &reading(SITE, &id))).await;
            assert_eq!(read().await, Ok(email()));
            let overview = device(setup, VAULT, None).await;
            assert_eq!(overview["items"][0]["bots"], Value::Null);
            assert_eq!(overview["items"][0]["approval"], "auto");
            // Only the bot: its turn would otherwise end the call first.
            sqlx::query("UPDATE croffle.bot_records SET deleted_at = now() WHERE id = $1")
                .bind(later)
                .execute(setup.pool())
                .await
                .expect("delete bot");
            assert_eq!(read().await, Err(Fault::Forbidden));
        },
    )
    .await;
}

#[tokio::test]
async fn a_linked_item_asks_only_for_the_email_and_a_lock_stops_the_answer() {
    isolated(
        "plain::a_linked_item_asks_only_for_the_email_and_a_lock_stops_the_answer",
        async |setup| {
            const EMAIL: &str = "op://example-vault/example-login/email";
            let (_, mut reader, provider) = catalog::reader(setup, &[setup.bot]).await;
            let mut body = login(setup);
            body["item"]["provider"] = provider["id"].clone();
            body["values"] = json!({"email":EMAIL, "password":REFERENCE});
            let action = reading(SITE, &save(setup, &body).await);
            let request = json!({"kind":"op", "config":{"token":TOKEN}, "reference":EMAIL});
            let value = || FIRST_USER.as_bytes().to_vec();
            let (answer, ()) = tokio::join!(
                setup.execute(&action),
                catalog::answer(&mut reader, request.clone(), value(), async {})
            );
            assert_eq!(answer, Ok(email()));

            // The next request is again for the email: the password was not
            // asked for in between.
            let (answer, ()) = tokio::join!(
                setup.execute(&action),
                catalog::answer(&mut reader, request, value(), async {
                    device(setup, VAULT, Some(&json!({"op":"lock"}))).await;
                })
            );
            assert!(answer.is_err(), "{answer:?}");
            let outcomes = activity(setup).await;
            let read = outcomes.iter().filter(|row| row.0 == "read").count();
            assert_eq!((outcomes.len(), read), (2, 1), "{outcomes:?}");
            sealed(setup, 2).await;
        },
    )
    .await;
}
