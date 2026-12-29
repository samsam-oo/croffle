//! Typing a saved field into a node's desktop, against a real node link. The
//! node echoes what it typed, as Cua Driver can.

use super::super::manage_tools::caused;
use super::channel::Answer;
use super::*;

#[path = "desktop_locks.rs"]
mod locks;

const LOOK: &str = r#"/computer {"type":"get_window_state","pid":42,"window_id":7}"#;

/// A `save_item` request for a new item that `bot` may type on a desktop.
fn typed_item(bot: i64, name: &str, value: &str) -> Value {
    json!({"op":"save_item", "epoch":0, "item":{
        "id":"", "name":name, "origin":"", "fields":[password()],
        "bots":[bot], "approval":"auto", "desktop":true, "expires_at":null, "provider":null
    }, "values":{"password":value}})
}

async fn save(setup: &Setup, body: &Value) -> Value {
    let overview = device(setup, VAULT, Some(body)).await;
    named(&overview, &body["item"]["name"])
}

fn named(overview: &Value, name: &Value) -> Value {
    let items = overview["items"].as_array().expect("items");
    let item = items.iter().find(|item| item["name"] == *name);
    item.expect("saved item").clone()
}

fn typing(id: &Value) -> Value {
    json!({"op":"type_desktop", "item_id":id, "field_id":"password"})
}

async fn call(setup: &Setup, body: &Value) -> Result<Value, Fault> {
    let text = setup.execute(&format!("/secrets {body}")).await?;
    private_free(&text);
    Ok(serde_json::from_str(&text).expect("JSON answer"))
}

async fn listed(setup: &Setup) -> Value {
    call(setup, &json!({"op":"desktop_items"}))
        .await
        .expect("desktop items")["items"]
        .clone()
}

/// The outcomes of dispatched uses, which the Inbox shows, and of all.
async fn activity(setup: &Setup) -> (Vec<String>, Vec<String>) {
    let rows: Vec<(String, String, bool, bool)> = sqlx::query_as(
        "SELECT origin, outcome, automatic, dispatched_at_ms IS NOT NULL \
         FROM croffle.vault_activity WHERE bot = $1 ORDER BY position",
    )
    .bind(setup.bot)
    .fetch_all(setup.pool())
    .await
    .expect("activity");
    assert!(rows.iter().all(|row| row.0 == "desktop" && row.2 == row.3));
    let used = rows.iter().filter(|row| row.3).map(|row| row.1.clone());
    (
        used.collect(),
        rows.iter().map(|row| row.1.clone()).collect(),
    )
}

/// The setup's own link, which a new one of the same node replaces.
async fn link(setup: &Setup) -> Node {
    Node::connect(setup.harness.addr(), &setup.node.key).await
}

async fn status(call: JoinHandle<Result<String, Fault>>) -> Value {
    let text = finished(call).await.expect("fixed outcome");
    private_free(&text);
    let answer: Value = serde_json::from_str(&text).expect("outcome");
    assert_eq!(answer.as_object().expect("object").len(), 1);
    answer["status"].clone()
}

#[tokio::test]
async fn a_typed_value_reaches_only_the_node() {
    isolated(
        "desktop::a_typed_value_reaches_only_the_node",
        async |setup| {
            let mut link = link(setup).await;
            let item = save(setup, &typed_item(setup.bot, "Billing app", SAVED)).await;
            assert_eq!(item["desktop"], true);
            assert_eq!(item["bots"], json!([setup.bot]));
            let id = &item["id"];
            assert_eq!(
                listed(setup).await,
                json!([{"id":id, "name":"Billing app", "fields":[password()]}])
            );
            for (query, count) in [(" bILL", 1), ("password", 0)] {
                let found = call(setup, &json!({"op":"desktop_items", "query":query}))
                    .await
                    .expect("query");
                assert_eq!(found["items"].as_array().expect("items").len(), count);
            }

            let mut bound = typing(id);
            bound["pid"] = json!(42);
            assert_eq!(call(setup, &bound).await, Err(Fault::Invalid));
            bound["window_id"] = json!(7);
            // Like any other input, it needs a recent look at its window.
            assert_eq!(call(setup, &bound).await, Err(Fault::Conflict));
            let look = async |link: &mut Node| {
                let task = setup.spawn(setup.turn, LOOK);
                let (id, name, _) = link.task().await;
                assert_eq!(name, "computer_observe");
                link.answer_with(id, "Billing app", false, png()).await;
                finished(task).await.expect("the window");
            };
            look(&mut link).await;

            let action = format!("/secrets {bound}");
            for (failed, answer, outcome) in
                [(false, "typed", "submitted"), (true, "failed", "failed")]
            {
                let before = setup.screens().await.len();
                let task = setup.spawn(setup.turn, &action);
                let (task_id, name, arguments) = link.task().await;
                assert_eq!(name, "computer");
                assert_eq!(
                    arguments,
                    json!({"action":{"type":"type", "pid":42, "window_id":7, "text":SAVED}})
                );
                // The use is recorded and shown before the node answers.
                let shown = setup.screen_shown(before + 1).await;
                assert_eq!(shown.4, setup.screen(setup.node.id));
                assert_eq!(
                    activity(setup).await.0.last().map(String::as_str),
                    Some("dispatched")
                );
                let echo = format!("typed {SAVED} into the window");
                link.answer(task_id, &echo, failed).await;
                assert_eq!(status(task).await, answer);
                assert_eq!(
                    activity(setup).await.0.last().map(String::as_str),
                    Some(outcome)
                );
            }
            // What failed is not sent again before another look.
            assert_eq!(call(setup, &bound).await, Err(Fault::Conflict));
            look(&mut link).await;

            // Only the turn's looks are logged as calls, and nothing asks.
            let log = setup.log().await;
            let looks = [
                "user",
                "ai_started",
                "ai_tool",
                AI_SCREEN,
                "result",
                AI_SCREEN,
                AI_SCREEN,
                "ai_tool",
                AI_SCREEN,
                "result",
            ];
            assert!(log.iter().map(|event| event.0.as_str()).eq(looks));
            let approvals: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.approvals")
                .fetch_one(setup.pool())
                .await
                .expect("count approvals");
            assert_eq!(approvals, 0);
            private_free(&format!("{log:?}"));
            let overview = device(setup, VAULT, None).await;
            assert_eq!(overview["activity"][0]["origin"], "desktop");
            assert_eq!(overview["protected_bots"], json!([]));
            let inbox = device(setup, "/api/inbox", None).await;
            let notices = inbox["items"].as_array().expect("inbox").iter();
            assert_eq!(
                notices
                    .filter(|item| {
                        item["title"] == "A bot typed a saved value on a node's desktop"
                    })
                    .count(),
                2
            );
            sealed(setup, 1).await;
        },
    )
    .await;
}

#[tokio::test]
async fn a_channel_message_types_only_on_auto() {
    isolated(
        "desktop::a_channel_message_types_only_on_auto",
        async |setup| {
            let mut link = link(setup).await;
            let item = save(setup, &typed_item(setup.bot, "Billing app", SAVED)).await;
            let action = format!("/secrets {}", typing(&item["id"]));
            let answer = Answer::start(setup).await;
            let (typed, ()) = tokio::join!(answer.run(&action), async {
                let (id, name, arguments) = link.task().await;
                assert_eq!(name, "computer");
                assert_eq!(arguments["action"]["text"], SAVED);
                link.answer(id, SAVED, false).await;
            });
            assert_eq!(typed, Ok(json!({"status":"typed"}).to_string()));
            assert_eq!(activity(setup).await.0, ["submitted"]);
            setup.store_approvals(setup.bot, &["computer"]).await;
            assert_eq!(answer.run(&action).await, Err(Fault::Forbidden));
            assert_eq!(activity(setup).await.0, ["submitted"]);
        },
    )
    .await;
}

#[tokio::test]
async fn typing_needs_the_setting_an_automatic_grant_and_typeable_text() {
    isolated(
        "desktop::typing_needs_the_setting_an_automatic_grant_and_typeable_text",
        async |setup| {
            let mut link = link(setup).await;
            let key = &setup.device.key;
            let (other, ..) = setup.chat_of("Other").await;
            let valid = typed_item(setup.bot, "Allowed", SAVED);
            for (field, value) in [
                ("approval", json!("ask")),
                ("bots", json!([])),
                ("desktop", json!(false)),
            ] {
                let mut body = valid.clone();
                body["item"][field] = value;
                denied(setup, key, VAULT, &body).await;
            }

            let mut refused = Vec::new();
            for (name, field, value) in [
                ("Off", "desktop", json!(false)),
                ("Old client", "desktop", Value::Null),
                ("Another bot", "bots", json!([other])),
                ("Expired", "expires_at", json!(1)),
            ] {
                let mut body = typed_item(setup.bot, name, SAVED);
                body["item"]["origin"] = json!(SITE);
                body["item"][field] = value;
                if name == "Old client" {
                    let item = body["item"].as_object_mut().expect("item");
                    item.remove("desktop");
                    item["approval"] = json!("ask");
                }
                let item = save(setup, &body).await;
                assert_eq!(item["desktop"], field != "desktop");
                refused.push(item["id"].clone());
            }
            assert_eq!(listed(setup).await, json!([]));
            let allowed = save(setup, &valid).await;
            assert_eq!(listed(setup).await.as_array().expect("items").len(), 1);

            // Turning it off is a new revision; the old one is worth nothing.
            let edit = |item: &Value, desktop: bool| {
                let mut item = item.clone();
                item["origin"] = json!("");
                item["desktop"] = json!(desktop);
                if !desktop {
                    item["bots"] = json!([]);
                    item["approval"] = json!("ask");
                }
                json!({"op":"save_item", "epoch":0, "item":item, "values":{}})
            };
            let off = save(setup, &edit(&allowed, false)).await;
            assert_ne!(off["id"], allowed["id"]);
            refused.extend([allowed["id"].clone(), off["id"].clone()]);
            let mut on = off.clone();
            on["bots"] = json!([setup.bot]);
            on["approval"] = json!("auto");
            let on = save(setup, &edit(&on, true)).await;
            let id = &on["id"];
            for id in &refused {
                assert_eq!(call(setup, &typing(id)).await, Err(Fault::Forbidden));
            }
            let mut unknown = typing(id);
            unknown["field_id"] = json!("username");
            assert_eq!(call(setup, &unknown).await, Err(Fault::Forbidden));

            // It is no grant for a website.
            let service = setup.browser.serve();
            let search = json!({"op":"search", "origin":SITE, "query":"Allowed"});
            assert_eq!(call(setup, &search).await, Ok(json!({"items":[]})));
            snapshot(setup, &service, BINDING).await;
            assert_eq!(call(setup, &item_request(id)).await, Err(Fault::Forbidden));
            service.idle().await;
            sqlx::query("DELETE FROM croffle.vault_activity")
                .execute(setup.pool())
                .await
                .expect("clear activity");

            for value in ["a\nb", "a\tb", &"a".repeat(2049)] {
                let item = save(
                    setup,
                    &typed_item(setup.bot, value.get(..1).expect("name"), value),
                )
                .await;
                assert_eq!(
                    call(setup, &typing(&item["id"])).await,
                    Ok(json!({"status":"failed"}))
                );
                let delete = json!({"op":"delete_item", "id":item["id"]});
                device(setup, VAULT, Some(&delete)).await;
            }

            // A file is neither listed nor typed, also beside other fields.
            let file = json!({"id":"key", "label":"Key file", "kind":"file"});
            for (fields, values, shown) in [
                (json!([file]), json!({"key":"QUJD"}), json!([])),
                (
                    json!([file, password()]),
                    json!({"key":"QUJD", "password":SAVED}),
                    json!([[password()]]),
                ),
            ] {
                let mut body = typed_item(setup.bot, "With a file", SAVED);
                body["item"]["fields"] = fields;
                body["values"] = values;
                let item = save(setup, &body).await;
                let found = json!({"op":"desktop_items", "query":"with a file"});
                let found = call(setup, &found).await.expect("query");
                let found = found["items"].as_array().expect("items").iter();
                let found: Vec<_> = found.map(|item| item["fields"].clone()).collect();
                assert_eq!(json!(found), shown);
                let mut key = typing(&item["id"]);
                key["field_id"] = json!("key");
                assert_eq!(call(setup, &key).await, Err(Fault::Invalid));
                let delete = json!({"op":"delete_item", "id":item["id"]});
                device(setup, VAULT, Some(&delete)).await;
            }

            setup.store_approvals(setup.bot, &["computer"]).await;
            assert_eq!(call(setup, &typing(id)).await, Err(Fault::Forbidden));
            setup.store_approvals(setup.bot, &[]).await;
            let action = format!("/secrets {}", typing(id));
            let delegated = caused(setup, setup.session, &[setup.bot], "assignment").await[0];
            assert_eq!(
                finished(setup.spawn(delegated, &action)).await,
                Err(Fault::Forbidden)
            );
            assert!(activity(setup).await.0.is_empty());

            // The first thing the node got is what a schedule may type.
            let scheduled = caused(setup, setup.session, &[setup.bot], "scheduled").await[0];
            let task = setup.spawn(scheduled, &action);
            let (task_id, name, arguments) = link.task().await;
            assert_eq!(name, "computer");
            assert_eq!(arguments, json!({"action":{"type":"type", "text":SAVED}}));
            link.answer(task_id, SAVED, false).await;
            assert_eq!(status(task).await, "typed");
            assert_eq!(
                activity(setup).await,
                (
                    vec!["submitted".to_owned()],
                    [
                        "failed",
                        "failed",
                        "failed",
                        "denied",
                        "denied",
                        "denied",
                        "submitted"
                    ]
                    .map(str::to_owned)
                    .to_vec()
                )
            );

            // A call that no link carried is no use.
            setup.update(setup.turn, false, HOUR).await;
            drop(link);
            let mut offline = typing(id);
            offline["node"] = json!(setup.node.id);
            let gone = tokio::time::timeout(WAIT, async {
                loop {
                    let nodes = device(setup, "/api/nodes", None).await.to_string();
                    if !nodes.contains("\"online\":true") {
                        assert!(nodes.contains("\"online\":false"));
                        return;
                    }
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            });
            gone.await.expect("link ends in time");
            assert_eq!(call(setup, &typing(id)).await, Err(Fault::Unavailable));
            assert_eq!(call(setup, &offline).await, Ok(json!({"status":"failed"})));
            assert_eq!(activity(setup).await.0.len(), 1);
            device(setup, VAULT, Some(&json!({"op":"lock"}))).await;
            assert_eq!(call(setup, &typing(id)).await, Err(Fault::Forbidden));
        },
    )
    .await;
}

#[tokio::test]
async fn an_item_without_an_origin_inherits_a_connection_only_for_typing() {
    isolated(
        "desktop::an_item_without_an_origin_inherits_a_connection_only_for_typing",
        async |setup| {
            let provider = json!({"op":"save_provider", "epoch":0, "provider":{
                "id":"", "name":"Work", "kind":"op", "node":null, "bots":[setup.bot],
                "fields":[{"id":"token", "label":"Service account token", "kind":"api_key"}]
            }, "values":{"token":TOKEN}});
            let overview = device(setup, VAULT, Some(&provider)).await;
            let mut provider = overview["providers"][0].clone();
            let mut body = typed_item(setup.bot, "Linked", REFERENCE);
            body["item"]["provider"] = provider["id"].clone();
            let item = save(setup, &body).await;
            assert_eq!(item["bots"], json!([setup.bot]));
            assert_eq!(item["approval"], "auto");
            assert_eq!(item["desktop"], true);
            let items = listed(setup).await;
            assert_eq!(
                items,
                json!([{"id":item["id"], "name":"Linked", "fields":[password()]}])
            );
            // What the editor sends back is accepted, also when switched off.
            let mut edit = json!({"op":"save_item", "epoch":0, "item":item, "values":{}});
            edit["item"] = save(setup, &edit).await;
            provider["bots"] = json!([]);
            let revoke = json!({"op":"save_provider", "epoch":0, "provider":provider, "values":{}});
            let revoked = named(&device(setup, VAULT, Some(&revoke)).await, &json!("Linked"));
            assert_eq!(revoked["bots"], json!([]));
            assert_eq!(listed(setup).await, json!([]));
            assert_eq!(
                call(setup, &typing(&revoked["id"])).await,
                Err(Fault::Forbidden)
            );
            edit["item"] = revoked;
            edit["item"]["desktop"] = json!(false);
            assert_eq!(save(setup, &edit).await["desktop"], false);
        },
    )
    .await;
}

#[tokio::test]
async fn a_linked_value_is_read_for_the_node_only_while_its_connection_allows() {
    isolated(
        "desktop::a_linked_value_is_read_for_the_node_only_while_its_connection_allows",
        async |setup| {
            let mut link = link(setup).await;
            let (_, mut reader, mut provider) = catalog::reader(setup, &[setup.bot]).await;
            let request = json!({"kind":"op", "config":{"token":TOKEN}, "reference":REFERENCE});
            let mut bound = typing(&Value::Null);
            bound["pid"] = json!(42);
            bound["window_id"] = json!(7);
            let look = async |link: &mut Node| {
                let task = setup.spawn(setup.turn, LOOK);
                let (id, ..) = link.task().await;
                link.answer_with(id, "Sign in", false, png()).await;
                finished(task).await.expect("the window");
            };
            let mut items = Vec::new();
            for (name, origin) in [("No website", ""), ("Website", SITE)] {
                let mut body = typed_item(setup.bot, name, REFERENCE);
                body["item"]["origin"] = json!(origin);
                body["item"]["provider"] = provider["id"].clone();
                let item = save(setup, &body).await;
                bound["item_id"] = item["id"].clone();
                look(&mut link).await;
                let task = setup.spawn(setup.turn, &format!("/secrets {bound}"));
                let value = SAVED.as_bytes().to_vec();
                catalog::answer(&mut reader, request.clone(), value, async {}).await;
                let (id, tool, arguments) = link.task().await;
                assert_eq!(tool, "computer");
                assert_eq!(
                    arguments,
                    json!({"action":{"type":"type", "pid":42, "window_id":7, "text":SAVED}})
                );
                let echo = format!("typed {SAVED} of {REFERENCE}");
                link.answer(id, &echo, false).await;
                assert_eq!(status(task).await, "typed", "{name}");
                items.push(item);
            }

            // Taken from the connection while its reader is asked.
            look(&mut link).await;
            let task = setup.spawn(setup.turn, &format!("/secrets {bound}"));
            provider["bots"] = json!([]);
            let revoke = json!({"op":"save_provider", "epoch":0, "provider":provider, "values":{}});
            let value = SAVED.as_bytes().to_vec();
            catalog::answer(&mut reader, request, value, async {
                device(setup, VAULT, Some(&revoke)).await;
            })
            .await;
            assert_eq!(status(task).await, "failed");
            // And from then on, by its old and its new revision.
            assert_eq!(listed(setup).await, json!([]));
            let overview = device(setup, VAULT, None).await;
            for item in items {
                let current = named(&overview, &item["name"]);
                assert_ne!(current["id"], item["id"]);
                for id in [&item["id"], &current["id"]] {
                    bound["item_id"] = id.clone();
                    assert_eq!(call(setup, &bound).await, Err(Fault::Forbidden));
                }
            }

            // The node's next call is the probe: nothing more was typed.
            let task = setup.spawn(setup.turn, "/run echo probe");
            let (id, tool, _) = link.task().await;
            assert_eq!(tool, "shell");
            link.answer(id, "probe", false).await;
            finished(task).await.expect("probe");
            assert_eq!(activity(setup).await.0, ["submitted", "submitted"]);
            private_free(&format!("{:?}", setup.log().await));
            private_free(&overview.to_string());
            sealed(setup, 3).await;
        },
    )
    .await;
}
