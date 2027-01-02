use super::*;
use crate::support::{NO_PINS, asks_for_pins};
use croffle_engine::chat::{acp, schedule};

impl Setup {
    async fn coding(&self, args: Value) -> Value {
        let reply = self
            .execute(&format!("/acp {args}"))
            .await
            .expect("bot action");
        serde_json::from_str(&reply).expect("tool result")
    }
    async fn worker(&self) -> i64 {
        let start = self
            .coding(json!({"op":"start","node":self.node.id,"folder":"shop","task":"Fix tests"}))
            .await;
        start["id"].as_i64().expect("session ID")
    }
    async fn device_action(&self, op: &str, args: Value) -> Result<Value, Fault> {
        acp::execute(self.pool(), &self.hub, self.other.id, None, op, args).await
    }
    async fn detail(&self, id: i64) -> Value {
        self.device_action("detail", json!({"id":id}))
            .await
            .expect("app detail")
    }
    async fn exchange(&mut self, op: &str, result: Value) -> Value {
        let (pool, hub) = (self.pool().clone(), self.hub.clone());
        let pass = tokio::spawn(async move { acp::pass(&pool, &hub).await });
        let (id, call) = loop {
            let task = self.link.next().await;
            let req: Value = serde_json::from_str(&task.text).expect("node request");
            if !asks_for_pins(&req) {
                break (task.id, req);
            }
            self.link.answer(task.id, NO_PINS, true).await;
        };
        assert_eq!(call["method"], "croffle/acp");
        assert_eq!(call["params"]["op"], op);
        let reply = if result.is_null() {
            json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"unknown method"}})
        } else {
            json!({"jsonrpc":"2.0","id":id,"result":result})
        };
        self.link
            .send(Frame {
                kind: "result".into(),
                id,
                text: reply.to_string(),
                ..Default::default()
            })
            .await;
        finished(pass).await.expect("pass");
        call["params"].clone()
    }
    async fn progress(&mut self, events: Value) {
        self.exchange("poll", json!({"events":events})).await;
    }
}

#[tokio::test]
async fn acp_drain_refuses_new_work_but_keeps_existing_worker_controls() {
    let s = Setup::start().await;
    let id = s.worker().await;
    s.hub.drain().stop();
    assert_eq!(
        s.device_action("instruct", json!({"id":id,"text":"More work"}))
            .await,
        Err(Fault::Unavailable),
    );
    assert_eq!(
        s.execute(&format!(
            "/acp {}",
            json!({
                "op":"start","node":s.node.id,"folder":"shop","task":"New work",
            })
        ))
        .await,
        Err(Fault::Unavailable),
    );
    s.device_action("stop", json!({"id":id}))
        .await
        .expect("stop still works");
    acp::pass(s.pool(), &s.hub)
        .await
        .expect("finish pending worker");
    assert_eq!(s.detail(id).await["session"]["state"], "stopped");
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.acp_sessions")
        .fetch_one(s.pool())
        .await
        .expect("worker count");
    assert_eq!(count, 1, "no new coding session was committed");
    s.harness.finish().await;
}

#[tokio::test]
async fn acp_permission_is_for_one_complete_request_and_never_for_the_bot() {
    let mut s = Setup::start().await;
    let id = s.worker().await;
    let pending = s.detail(id).await["session"]["pending"].clone();
    assert_eq!(pending["kind"], "start");
    assert!(
        pending["text"]
            .as_str()
            .expect("task")
            .contains("Fix tests")
    );
    let args = json!({"id":id,"request_id":pending["id"],"allow":true});
    assert!(
        s.execute(&format!(
            "/acp {}",
            json!({"op":"decide","id":id,"request_id":pending["id"],"allow":true})
        ))
        .await
        .is_err()
    );
    s.device_action("decide", args.clone())
        .await
        .expect("approve start");
    assert_eq!(s.exchange("start", json!({})).await["task"], "Fix tests");
    let command = "Bash {\"command\":\"make test\"}";
    s.progress(json!([{"kind":"approval","text":command}]))
        .await;
    assert_eq!(s.device_action("decide", args).await, Err(Fault::Conflict));
    let pending = s.detail(id).await["session"]["pending"].clone();
    assert_eq!(pending["text"], command);
    s.device_action(
        "decide",
        json!({"id":id,"request_id":pending["id"],"allow":false}),
    )
    .await
    .expect("deny");
    assert_eq!(s.exchange("decide", json!({})).await["allow"], false);
    s.coding(json!({"op":"stop","id":id})).await;
    s.exchange("stop", json!({})).await;
    assert_eq!(s.detail(id).await["session"]["state"], "stopped");
    assert!(acp::pending(s.pool()).await.expect("wakes").is_empty());
    s.harness.finish().await;
}

#[tokio::test]
async fn acp_questions_cap_sensitive_choices_and_auto_permissions() {
    let mut s = Setup::start_in(ApprovalMode::Auto).await;
    let id = s.worker().await;
    s.exchange("start", json!({})).await;
    s.progress(json!([{"kind":"approval","text":"Bash: make test"}]))
        .await;
    assert_eq!(s.exchange("decide", json!({})).await["allow"], true);
    for text in [
        "Deploy?",
        "푸시할까요?",
        "Delete it?",
        "Which product?",
        "What color?",
        "결제할까요?",
    ] {
        s.progress(json!([{"kind":"question","text":text}])).await;
        let detail = s.detail(id).await;
        assert_eq!(detail["session"]["state"], "question");
        let request = detail["session"]["pending"]["id"].clone();
        assert!(
            s.execute(&format!(
                "/acp {}",
                json!({"op":"answer","id":id,"request_id":request,"text":"Yes","reason":"test"})
            ))
            .await
            .is_err()
        );
        s.device_action("answer", json!({"id":id,"request_id":request,"text":"No"}))
            .await
            .expect("user answer");
        assert_eq!(s.exchange("answer", json!({})).await["text"], "No");
    }
    for _ in 0..3 {
        s.progress(json!([{"kind":"question","text":"Which test runner?"}]))
            .await;
        let detail = s.detail(id).await;
        assert_eq!(detail["session"]["state"], "bot_question");
        s.coding(json!({"op":"answer","id":id,"request_id":detail["session"]["pending"]["id"],"text":"Vitest","reason":"Existing tests"})).await;
        assert_eq!(s.exchange("answer", json!({})).await["text"], "Vitest");
    }
    s.progress(json!([{"kind":"question","text":"Which test runner?"}]))
        .await;
    let detail = s.detail(id).await;
    assert_eq!(detail["session"]["state"], "question");
    assert_eq!(
        detail["steps"]
            .as_array()
            .expect("steps")
            .iter()
            .filter(|v| v["kind"] == "bot_answer" && v["reason"] == "Existing tests")
            .count(),
        3
    );
    acp::recover(s.pool()).await.expect("restart");
    assert!(
        s.detail(id).await["session"]["result"]
            .as_str()
            .expect("restart result")
            .contains("interrupted_unknown")
    );
    acp::pass(s.pool(), &s.hub).await.expect("no replay");
    s.harness.finish().await;
}

#[tokio::test]
async fn acp_output_with_a_private_key_end_marker_is_withheld() {
    let mut s = Setup::start_in(ApprovalMode::Auto).await;
    let id = s.worker().await;
    s.exchange("start", json!({})).await;
    s.progress(json!([{
        "kind":"output",
        "text":"YQ==\n-----END PRIVATE KEY-----\n",
        "size":30000,
        "cut":true
    }]))
    .await;
    let detail = s
        .device_action("detail", json!({"id":id}))
        .await
        .expect("detail");
    let body = s
        .device_action("body", json!({"id":id,"step":detail["steps"][0]["id"]}))
        .await
        .expect("body");
    assert_eq!(body["text"], croffle_engine::guard::WITHHELD);
    s.harness.finish().await;
}

#[tokio::test]
async fn acp_large_bodies_are_guarded_and_completion_read_consumes_only_the_final_wake() {
    let mut s = Setup::start_in(ApprovalMode::Auto).await;
    let id = s.worker().await;
    let key = s.exchange("start", json!({})).await["id"].clone();
    s.coding(json!({"op":"instruct","id":id,"text":"Also lint"}))
        .await;
    s.progress(json!([{"kind":"diff","text":"+private body","added":1,"removed":0,"file":"shop.rs","size":90000,"cut":true},{"kind":"output","text":fake_credential()},{"kind":"done","text":"Fixed"}])).await;
    assert!(acp::pending(s.pool()).await.expect("wakes").is_empty());
    let follow = s.exchange("instruct", json!({})).await;
    assert_eq!(follow["id"], key);
    assert_eq!(follow["text"], "Also lint");
    s.progress(json!([{"kind":"done","text":"Lint passed"}]))
        .await;
    let page = s
        .device_action("detail", json!({"id":id,"limit":2}))
        .await
        .expect("latest");
    assert_eq!(page["more"], true);
    let older = s
        .device_action(
            "detail",
            json!({"id":id,"before":page["steps"][0]["id"],"limit":2}),
        )
        .await
        .expect("older");
    assert!(!older.to_string().contains("private body"));
    let diff = &older["steps"][0];
    assert_eq!(diff["file"], "shop.rs");
    assert_eq!(diff["added"], 1);
    assert_eq!(
        s.device_action("body", json!({"id":id,"step":diff["id"]}))
            .await
            .expect("diff"),
        json!({"text":"+private body","size":90000,"cut":true})
    );
    let masked = s
        .device_action("body", json!({"id":id,"step":older["steps"][1]["id"]}))
        .await
        .expect("output");
    assert!(!masked.to_string().contains(&fake_credential()));
    assert_eq!(masked["cut"], true);
    assert_eq!(schedule::pass(&s.chat, &s.channels).await, Ok(0));
    assert_eq!(acp::pending(s.pool()).await.expect("wakes").len(), 1);
    assert_eq!(
        s.coding(json!({"op":"detail","id":id})).await["session"]["result"],
        "Lint passed"
    );
    assert!(acp::pending(s.pool()).await.expect("wakes").is_empty());
    s.coding(json!({"op":"instruct","id":id,"text":"Check"}))
        .await;
    s.exchange("instruct", json!({})).await;
    s.progress(json!([{"kind":"done","text":"Checked"}])).await;
    sqlx::query(
        "UPDATE croffle.sessions SET ai_turn=NULL,lease=NULL,lease_expires=NULL WHERE id=$1",
    )
    .bind(s.session)
    .execute(s.pool())
    .await
    .expect("idle");
    assert_eq!(schedule::pass(&s.chat, &s.channels).await, Ok(1));
    assert_eq!(schedule::pass(&s.chat, &s.channels).await, Ok(0));
    s.harness.finish().await;
}

#[tokio::test]
async fn acp_inputs_keep_the_first_memory_restriction_through_completion() {
    for operation in ["start", "link", "instruct", "queued", "answer"] {
        let mut s = Setup::start_in(ApprovalMode::Auto).await;
        let original_chat = s.session;
        let original_turn = s.turn;
        let mut id = None;
        if operation != "start" {
            let worker = s.worker().await;
            s.exchange("start", json!({})).await;
            if operation == "instruct" {
                s.progress(json!([{"kind":"done","text":"Initial work complete"}]))
                    .await;
            } else if operation == "answer" {
                s.progress(json!([{"kind":"question","text":"Which test runner?"}]))
                    .await;
            }
            id = Some(worker);
        }
        if operation == "link" {
            s.session = sqlx::query_scalar(
                "INSERT INTO croffle.sessions (bot_id, is_primary) VALUES ($1, false) RETURNING id",
            )
            .bind(s.bot)
            .fetch_one(s.pool())
            .await
            .expect("second chat");
        }
        s.turn = s.start_turn(s.bot, s.session).await;
        let restricted = s.turn;
        sqlx::query(
            "INSERT INTO croffle.turn_chains (turn,root,depth,memory_restricted) \
             VALUES ($1,$1,1,true)",
        )
        .bind(restricted)
        .execute(s.pool())
        .await
        .expect("restricted source");
        let id = if let Some(id) = id {
            match operation {
                "link" => {
                    s.coding(json!({"op":"link","id":id})).await;
                }
                "answer" => {
                    let pending = s.detail(id).await["session"]["pending"].clone();
                    assert!(
                        s.execute(&format!(
                            "/acp {}",
                            json!({"op":"answer","id":id,"request_id":pending["id"],"text":"Deploy","reason":"Existing tests"})
                        ))
                        .await
                        .is_err()
                    );
                    let source: i64 =
                        sqlx::query_scalar("SELECT turn FROM croffle.acp_sessions WHERE id=$1")
                            .bind(id)
                            .fetch_one(s.pool())
                            .await
                            .expect("rejected input leaves source unchanged");
                    assert_eq!(source, original_turn);
                    s.coding(json!({"op":"answer","id":id,"request_id":pending["id"],"text":"Vitest","reason":"Existing tests"})).await;
                    assert_eq!(s.exchange("answer", json!({})).await["text"], "Vitest");
                }
                _ => {
                    s.coding(json!({"op":"instruct","id":id,"text":"Check tests"}))
                        .await;
                    if operation == "instruct" {
                        assert_eq!(
                            s.exchange("instruct", json!({})).await["text"],
                            "Check tests"
                        );
                    } else {
                        s.progress(json!([{"kind":"done","text":"Initial work complete"}]))
                            .await;
                        assert_eq!(
                            s.exchange("instruct", json!({})).await["text"],
                            "Check tests"
                        );
                    }
                }
            }
            id
        } else {
            let id = s.worker().await;
            s.exchange("start", json!({})).await;
            id
        };
        s.progress(json!([{"kind":"done","text":"Restricted work complete"}]))
            .await;

        // Neither another restricted turn nor an unrestricted turn may replace
        // the first restricted source, including after a warm restart.
        s.turn = s.start_turn(s.bot, s.session).await;
        sqlx::query(
            "INSERT INTO croffle.turn_chains (turn,root,depth,memory_restricted) \
             VALUES ($1,$1,1,true)",
        )
        .bind(s.turn)
        .execute(s.pool())
        .await
        .expect("another restricted source");
        s.coding(json!({"op":"instruct","id":id,"text":"Check formatting"}))
            .await;
        s.exchange("instruct", json!({})).await;
        s.progress(json!([{"kind":"done","text":"Formatting checked"}]))
            .await;
        s.turn = s.start_turn(s.bot, s.session).await;
        s.coding(json!({"op":"instruct","id":id,"text":"Check types"}))
            .await;
        s.exchange("instruct", json!({})).await;
        s.progress(json!([{"kind":"done","text":"Types checked"}]))
            .await;
        s.device_action("instruct", json!({"id":id,"text":"Check owner request"}))
            .await
            .expect("owner instruction remains available");
        assert_eq!(
            s.exchange("instruct", json!({})).await["text"],
            "Check owner request"
        );
        s.progress(json!([{"kind":"done","text":"Owner request checked"}]))
            .await;
        let (source, answers): (i64, i32) =
            sqlx::query_as("SELECT turn,bot_answers FROM croffle.acp_sessions WHERE id=$1")
                .bind(id)
                .fetch_one(s.pool())
                .await
                .expect("completion source");
        assert_eq!(source, restricted, "{operation}");
        assert_eq!(answers, i32::from(operation == "answer"), "{operation}");
        sqlx::query(
            "UPDATE croffle.sessions SET ai_turn=NULL,lease=NULL,lease_expires=NULL \
             WHERE id=$1 OR id=$2",
        )
        .bind(original_chat)
        .bind(s.session)
        .execute(s.pool())
        .await
        .expect("idle chats");
        assert_eq!(schedule::pass(&s.chat, &s.channels).await, Ok(1));
        let (root, depth, restricted_wake): (i64, i16, bool) = sqlx::query_as(
            "SELECT c.root,c.depth,c.memory_restricted FROM croffle.acp_sessions a \
             JOIN croffle.turn_chains c ON c.turn=a.wake_turn WHERE a.id=$1",
        )
        .bind(id)
        .fetch_one(s.pool())
        .await
        .expect("completion chain");
        assert_eq!(
            (root, depth, restricted_wake),
            (restricted, 1, true),
            "{operation}"
        );
        s.harness.finish().await;
    }
}

#[tokio::test]
async fn acp_old_node_lost_worker_and_withdrawn_grant_are_terminal() {
    let mut s = Setup::start_in(ApprovalMode::Auto).await;
    let id = s.worker().await;
    s.exchange("start", Value::Null).await;
    assert_eq!(s.detail(id).await["session"]["result"], "unsupported_node");
    let id = s.worker().await;
    s.exchange("start", json!({})).await;
    s.exchange("poll", json!({"error":"session_lost"})).await;
    assert_eq!(s.detail(id).await["session"]["result"], "session_lost");
    let id = s.worker().await;
    s.exchange("start", json!({})).await;
    sqlx::query("DELETE FROM croffle.node_grants WHERE node_id=$1")
        .bind(s.node.id)
        .execute(s.pool())
        .await
        .expect("revoke");
    s.exchange("stop", json!({})).await;
    assert_eq!(s.detail(id).await["session"]["result"], "access_revoked");
    assert!(
        s.execute(&format!("/acp {}", json!({"op":"detail","id":id})))
            .await
            .is_err()
    );
    s.harness.finish().await;
}

#[tokio::test]
async fn acp_changed_files_are_summed_and_paged_apart_from_the_steps() {
    let mut s = Setup::start_in(ApprovalMode::Auto).await;
    let id = s.worker().await;
    s.exchange("start", json!({})).await;
    let edit = |file: &str, added: i64, removed: i64| json!({"kind":"diff","text":"+x\n","added":added,"removed":removed,"file":file});
    let mut events = vec![edit("a.rs", 2, 1)];
    events.extend((0..5).map(|n| edit(&format!("b{n}.rs"), 1, 0)));
    events.push(edit("a.rs", 3, 4));
    events.push(json!({"kind":"output","text":"one\ntwo"}));
    events.push(json!({"kind":"output","text":"one\ntwo\n"}));
    events.push(json!({"kind":"output","text":"end","size":90000,"cut":true}));
    s.progress(json!(events)).await;
    let detail = s.detail(id).await;
    assert_eq!(detail["changed"], json!({"files":6,"added":10,"removed":5}));
    let files = detail["files"].as_array().expect("files");
    assert_eq!(files.len(), 4);
    // The file of the latest edit comes first, with its edits in order.
    let steps = detail["steps"].as_array().expect("steps");
    assert_eq!(
        files[0],
        json!({"file":"a.rs","added":5,"removed":5,"edits":2,"steps":[steps[0]["id"],steps[6]["id"]]})
    );
    assert_eq!(files[1]["file"], "b4.rs");
    let lines: Vec<_> = steps.iter().skip(7).map(|v| v["lines"].clone()).collect();
    assert_eq!(lines, [json!(2), json!(2), Value::Null]);
    let page = s
        .device_action("detail", json!({"id":id,"files":4}))
        .await
        .expect("more files");
    assert_eq!(page["files"][0]["file"], "b1.rs");
    assert_eq!(page["files"].as_array().expect("page").len(), 2);
    assert_eq!(page["more"], false);
    // An older page repeats none of it, and the bot is told neither.
    let older = s
        .device_action("detail", json!({"id":id,"before":steps[9]["id"]}))
        .await
        .expect("older");
    assert!(older.get("files").is_none());
    let told = s.coding(json!({"op":"detail","id":id})).await;
    assert!(told.get("files").is_none() && told["session"].get("chats").is_none());
    assert!(
        s.execute(&format!(
            "/acp {}",
            json!({"op":"detail","id":id,"files":0})
        ))
        .await
        .is_err()
    );
    s.harness.finish().await;
}

#[tokio::test]
async fn acp_user_may_leave_one_question_to_the_bot() {
    let mut s = Setup::start_in(ApprovalMode::Auto).await;
    let id = s.worker().await;
    s.exchange("start", json!({})).await;
    sqlx::query("UPDATE croffle.acp_sessions SET bot_answers=3 WHERE id=$1")
        .bind(id)
        .execute(s.pool())
        .await
        .expect("cap reached");
    s.progress(json!([{"kind":"question","text":"What color?"}]))
        .await;
    let request = s.detail(id).await["session"]["pending"]["id"].clone();
    let choice = json!({"id":id,"request_id":request});
    assert!(
        s.execute(&format!(
            "/acp {}",
            json!({"op":"delegate","id":id,"request_id":request})
        ))
        .await
        .is_err()
    );
    s.device_action("delegate", choice.clone())
        .await
        .expect("left to the bot");
    assert_eq!(
        s.device_action("delegate", choice).await,
        Err(Fault::Conflict)
    );
    assert_eq!(s.detail(id).await["session"]["state"], "bot_question");
    assert_eq!(acp::pending(s.pool()).await.expect("wakes").len(), 1);
    s.coding(json!({"op":"answer","id":id,"request_id":request,"text":"The brand color","reason":"Design guide"}))
        .await;
    assert_eq!(
        s.exchange("answer", json!({})).await["text"],
        "The brand color"
    );
    // The next one is the user's again.
    s.progress(json!([{"kind":"question","text":"What color?"}]))
        .await;
    assert_eq!(s.detail(id).await["session"]["state"], "question");
    s.harness.finish().await;
}
