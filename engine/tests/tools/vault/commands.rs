//! Real saved Vault values cross only the upgraded node RPC boundary. The
//! mocked node deliberately echoes foreground secrets and masks background
//! output before it answers polling, as the trusted node implementation must.

use super::*;
use croffle_engine::chat::job;

const USER: &str = "test-command-user";
const VALUE: &str = "test-only-retained-value/ +?";

async fn save(setup: &Setup, approval: &str, commands: bool, origin: &str) -> Value {
    let name = format!("Command fixture {approval}-{commands}-{origin}");
    let overview = device(
        setup,
        VAULT,
        Some(&json!({
            "op":"save_item", "epoch":0,
            "item":{"id":"", "name":name, "origin":origin,
                "fields":[{"id":"username","kind":"text","label":"Username"}, password()],
                "bots":[setup.bot], "approval":approval, "commands":commands,
                "desktop":!commands && origin.is_empty(), "expires_at":null, "provider":null},
            "values":{"username":USER,"password":VALUE}
        })),
    )
    .await;
    overview["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["name"] == name)
        .expect("saved item")
        .clone()
}

fn templates(item: &Value) -> Vec<String> {
    let id = item["id"].as_str().expect("public revision");
    vec![
        "client".into(),
        format!("<vault:{id}:password>"),
        format!("prefix-<vault:{id}:password|base64>-suffix"),
        format!("<vault:{id}:password|url>"),
        format!("<vault:{id}:password|bearer>"),
        format!("<vault:{id}:username:password|basic>"),
        format!("<vault:{id}:username:password|join>"),
        format!("<vault:{id}:username:password|base64>"),
        "$(literal); --not-a-shell".into(),
    ]
}

fn forms() -> Vec<String> {
    let joined = format!("{USER}:{VALUE}");
    vec![
        VALUE.into(),
        USER.into(),
        STANDARD.encode(VALUE),
        "test-only-retained-value%2F%20%2B%3F".into(),
        format!("Bearer {VALUE}"),
        format!("Basic {}", STANDARD.encode(&joined)),
        joined.clone(),
        STANDARD.encode(joined),
    ]
}

fn assert_private(arguments: &Value) {
    let forms = forms();
    assert_eq!(
        arguments["argv"],
        json!([
            "client",
            VALUE,
            format!("prefix-{}-suffix", STANDARD.encode(VALUE)),
            forms[3],
            forms[4],
            forms[5],
            forms[6],
            forms[7],
            "$(literal); --not-a-shell"
        ])
    );
    let masks = arguments["masks"].as_array().expect("masks");
    for form in forms {
        assert!(masks.contains(&json!(form)), "missing echo mask");
    }
    assert!(
        arguments.get("command").is_none(),
        "never a rendered shell string"
    );
}

async fn no_leaks(setup: &Setup) {
    let forms = forms();
    let needles: Vec<_> = forms.iter().map(String::as_str).collect();
    crate::fakes::assert_no_secret(setup.pool(), &[], &needles).await;
}

async fn approve(setup: &Setup, after: i64, expected: &str) -> i64 {
    let approval = setup.pending(setup.turn, after).await;
    let action: String = sqlx::query_scalar("SELECT action FROM croffle.approvals WHERE id = $1")
        .bind(approval)
        .fetch_one(setup.pool())
        .await
        .expect("template approval");
    assert_eq!(action, expected);
    no_leaks(setup).await;
    assert_eq!(
        setup.chat.decide(setup.other.id, approval, true).await,
        Ok(None)
    );
    approval
}

#[tokio::test]
async fn transformed_run_preserves_useful_output_and_asks_even_when_commands_are_auto() {
    isolated(
        "commands::transformed_run_preserves_useful_output_and_asks_even_when_commands_are_auto",
        async |setup| {
            let mut node = Node::connect(setup.harness.addr(), &setup.node.key).await;
            let item = save(setup, "ask", true, "").await;
            let template = json!(templates(&item)).to_string();
            let action = format!("/run {template}");
            let task = setup.spawn(setup.turn, &action);
            let approval = approve(setup, 0, &format!("/run@{} {template}", setup.node.id)).await;
            let (id, tool, arguments) = node.task().await;
            assert_eq!(tool, "shell_private");
            assert_private(&arguments);
            let output = format!("fetched 3 records\n{}\n[exit status 0]", forms().join("\n"));
            node.answer(id, &output, false).await;
            let answer = finished(task).await.expect("masked output");
            assert!(answer.contains("fetched 3 records") && answer.contains("[redacted]"));
            for form in forms() {
                assert!(!answer.contains(&form));
            }
            assert!(
                setup
                    .log()
                    .await
                    .iter()
                    .any(|(kind, a, actor, text)| kind == "result"
                        && *a == approval
                        && *actor == setup.other.id
                        && text == "Command succeeded")
            );
            no_leaks(setup).await;
        },
    )
    .await;
}

#[tokio::test]
async fn private_run_masks_before_truncation_and_keeps_the_literal_credential_guard() {
    isolated(
        "commands::private_run_masks_before_truncation_and_keeps_the_literal_credential_guard",
        async |setup| {
            let mut node = Node::connect(setup.harness.addr(), &setup.node.key).await;
            let item = save(setup, "auto", true, "").await;
            let action = format!("/run {}", json!(templates(&item)));
            let task = setup.spawn(setup.turn, &action);
            let (id, tool, _) = node.task().await;
            assert_eq!(tool, "shell_private");
            let prefix = "fetched 3 records\n";
            let output = format!(
                "{prefix}{}{VALUE}",
                " ".repeat(12 * 1024 - prefix.len() - 10)
            );
            node.answer(id, &output, false).await;
            let answer = finished(task).await.expect("masked cut output");
            assert!(answer.starts_with(prefix));
            assert!(
                !answer.contains("test-only-"),
                "no partially truncated secret"
            );

            let task = setup.spawn(setup.turn, &action);
            let (id, tool, _) = node.task().await;
            assert_eq!(tool, "shell_private");
            node.answer(id, &format!("useful failure: {VALUE}"), true)
                .await;
            assert_eq!(
                finished(task).await,
                Ok("error: useful failure: [redacted]".into())
            );

            let credential = fake_credential();
            let task = setup.spawn(setup.turn, &action);
            let (id, tool, _) = node.task().await;
            assert_eq!(tool, "shell_private");
            node.answer(id, &credential, false).await;
            assert_eq!(finished(task).await, Err(Fault::Invalid));
            no_leaks(setup).await;
            crate::fakes::assert_no_secret(setup.pool(), &[], &[&credential]).await;
        },
    )
    .await;
}

#[tokio::test]
async fn paired_private_commands_recheck_revision_scope_and_turn_before_send() {
    isolated(
        "commands::paired_private_commands_recheck_revision_scope_and_turn_before_send",
        async |setup| {
            let mut item = save(setup, "ask", true, "").await;
            let mut after = 0;
            for change in ["deny", "revision", "scope", "turn"] {
                let action = format!("/run {}", json!(templates(&item)));
                let task = setup.spawn(setup.turn, &action);
                let approval = setup.pending(setup.turn, after).await;
                after = approval;
                if change == "deny" {
                    assert_eq!(
                        setup.chat.decide(setup.other.id, approval, false).await,
                        Ok(None)
                    );
                    assert_eq!(finished(task).await, Err(Fault::Forbidden));
                    continue;
                }
                match change {
                    "revision" => {
                        let mut edit = item.clone();
                        edit["name"] = json!("Revised command fixture");
                        let overview = device(
                            setup,
                            VAULT,
                            Some(&json!({
                                "op":"save_item", "epoch":0, "item":edit, "values":{}
                            })),
                        )
                        .await;
                        item = overview["items"]
                            .as_array()
                            .expect("items")
                            .iter()
                            .find(|item| item["name"] == "Revised command fixture")
                            .expect("revision")
                            .clone();
                    }
                    "scope" => nodes::grant(setup.pool(), setup.node.id, 0)
                        .await
                        .expect("withdraw shell"),
                    "turn" => {
                        setup.update(setup.turn, true, HOUR).await;
                        assert_eq!(finished(task).await, Err(Fault::Conflict));
                        setup.update(setup.turn, false, HOUR).await;
                        continue;
                    }
                    _ => unreachable!(),
                }
                assert_eq!(
                    setup.chat.decide(setup.other.id, approval, true).await,
                    Ok(None)
                );
                assert!(
                    finished(task).await.is_err(),
                    "{change} must prevent dispatch"
                );
                if change == "scope" {
                    nodes::grant(setup.pool(), setup.node.id, SHELL | FILES | SCREEN)
                        .await
                        .expect("restore grant");
                }
            }
            // Any wrongly queued private request appears before this probe.
            let mut node = Node::connect(setup.harness.addr(), &setup.node.key).await;
            let probe = setup.spawn(setup.turn, "/run echo probe");
            let (id, tool, _) = node.task().await;
            assert_eq!(tool, "shell");
            node.answer(id, "probe", false).await;
            finished(probe).await.expect("probe");
            no_leaks(setup).await;
        },
    )
    .await;
}

#[tokio::test]
async fn private_jobs_store_only_templates_and_keep_masked_output_after_the_turn() {
    isolated(
        "commands::private_jobs_store_only_templates_and_keep_masked_output_after_the_turn",
        async |setup| {
            let mut node = Node::connect(setup.harness.addr(), &setup.node.key).await;
            setup.store_approvals(setup.bot, &["commands"]).await;
            let item = save(setup, "auto", true, "").await;
            let template = json!(templates(&item)).to_string();
            let action = format!(
                "/job {}",
                json!({"op":"start", "command":template, "hours":2, "name":"Fetch records"})
            );
            let task = setup.spawn(setup.turn, &action);
            let shown = format!(
                "/job {{\"op\":\"start\",\"node\":{},\"command\":{},\"hours\":2}}",
                setup.node.id,
                json!(template)
            );
            approve(setup, 0, &shown).await;
            let (id, tool, arguments) = node.task().await;
            assert_eq!(tool, "shell_start_private");
            assert_private(&arguments);
            assert_eq!(arguments["seconds"], 7200);
            let key = arguments["id"].as_str().expect("key").to_owned();
            node.answer(id, r#"{"state":"running"}"#, false).await;
            let answer: Value =
                serde_json::from_str(&finished(task).await.expect("started")).expect("JSON");
            let job_id = answer["id"].as_i64().expect("job ID");
            let stored: (String, i64) = sqlx::query_as(
                "SELECT command, device_id FROM croffle.background_commands WHERE id = $1",
            )
            .bind(job_id)
            .fetch_one(setup.pool())
            .await
            .expect("stored template");
            assert_eq!(stored, (template, setup.other.id));
            let mut masks: Vec<_> = arguments["masks"]
                .as_array()
                .expect("masks")
                .iter()
                .map(|value| value.as_str().expect("mask"))
                .collect();
            masks.sort_unstable_by_key(|mask| std::cmp::Reverse(mask.len()));
            let mut output = format!("fetched 3 records\n{}", forms().join("\n"));
            for mask in masks {
                output = output.replace(mask, "[redacted]");
            }
            let (pool, hub, events) = (
                setup.pool().clone(),
                setup.hub.clone(),
                setup.events.clone(),
            );
            let pass = tokio::spawn(async move { job::pass(&pool, &hub, &events).await });
            for tail in [0, 8 * 1024] {
                let (id, tool, arguments) = node.task().await;
                assert_eq!(tool, "shell_poll");
                assert_eq!(arguments, json!({"id":key,"tail":tail}));
                node.answer(
                    id,
                    &json!({"state":"exited","code":0,"output":output,"cut":false}).to_string(),
                    false,
                )
                .await;
            }
            assert_eq!(finished(pass).await, Ok(()));
            let stored: Option<String> =
                sqlx::query_scalar("SELECT output FROM croffle.background_commands WHERE id = $1")
                    .bind(job_id)
                    .fetch_one(setup.pool())
                    .await
                    .expect("masked end");
            assert_eq!(stored.as_deref(), Some(output.as_str()));
            let read = setup.spawn(
                setup.turn,
                &format!("/job {}", json!({"op":"read","id":job_id})),
            );
            let (id, tool, _) = node.task().await;
            assert_eq!(tool, "shell_poll");
            node.answer(
                id,
                &json!({"state":"exited","code":0,"output":output,"cut":false}).to_string(),
                false,
            )
            .await;
            let read: Value =
                serde_json::from_str(&finished(read).await.expect("read")).expect("JSON");
            assert_eq!(read["output"], output);
            no_leaks(setup).await;
        },
    )
    .await;
}

#[tokio::test]
async fn private_commands_fail_closed_for_bad_targets_stale_approval_and_old_nodes() {
    isolated(
        "commands::private_commands_fail_closed_for_bad_targets_stale_approval_and_old_nodes",
        async |setup| {
            let mut node = Node::connect(setup.harness.addr(), &setup.node.key).await;
            for (commands, origin) in [(false, ""), (false, SITE)] {
                let item = save(setup, "auto", commands, origin).await;
                let action = format!("/run {}", json!(templates(&item)));
                assert_eq!(setup.execute(&action).await, Err(Fault::Forbidden));
            }
            let item = save(setup, "auto", true, "").await;
            let template = json!(templates(&item)).to_string();
            for job in [false, true] {
                let action = if job {
                    format!("/job {}", json!({"op":"start","command":template}))
                } else {
                    format!("/run {template}")
                };
                let task = setup.spawn(setup.turn, &action);
                let (id, tool, _) = node.task().await;
                assert_eq!(
                    tool,
                    if job {
                        "shell_start_private"
                    } else {
                        "shell_private"
                    }
                );
                let text = json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":VALUE}})
                    .to_string();
                node.send(Frame {
                    kind: "result".into(),
                    id,
                    text,
                    ..Frame::default()
                })
                .await;
                let answer = finished(task).await;
                assert!(
                    matches!(answer, Err(Fault::Invalid))
                        || answer.is_ok_and(|text| text.contains("too old"))
                );
                no_leaks(setup).await;
            }
            let failed = setup.spawn(
                setup.turn,
                &format!(
                    "/job {}",
                    json!({
                        "op":"start", "command":template
                    })
                ),
            );
            let (id, tool, _) = node.task().await;
            assert_eq!(tool, "shell_start_private");
            node.answer(id, &format!("refused {VALUE} {}", forms().join(" ")), true)
                .await;
            assert_eq!(finished(failed).await, Err(Fault::Unavailable));
            let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.background_commands")
                .fetch_one(setup.pool())
                .await
                .expect("no failed starts retained");
            assert_eq!(rows, 0);
            no_leaks(setup).await;
            let mut edited = item.clone();
            edited["approval"] = json!("ask");
            let overview = device(
                setup,
                VAULT,
                Some(&json!({"op":"save_item","epoch":0,"item":edited,"values":{}})),
            )
            .await;
            let current = overview["items"]
                .as_array()
                .expect("items")
                .iter()
                .find(|entry| entry["approval"] == "ask")
                .expect("updated item")
                .clone();
            let template = json!(templates(&current)).to_string();
            let task = setup.spawn(setup.turn, &format!("/run {template}"));
            let approval = setup.pending(setup.turn, 0).await;
            device(setup, VAULT, Some(&json!({"op":"lock"}))).await;
            assert_eq!(
                setup.chat.decide(setup.other.id, approval, true).await,
                Ok(None)
            );
            assert!(
                finished(task).await.is_err(),
                "lock epoch invalidates approved plan"
            );
            no_leaks(setup).await;
        },
    )
    .await;
}
