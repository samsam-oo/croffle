//! Restart in the middle of a real fake-provider turn, preserving accepted
//! messages rather than synthesizing a second user command from history.

use super::*;

fn head(env: &Env, text: &str) -> tokio::task::JoinHandle<Result<(), Fault>> {
    let (chat, device, session) = (env.chat.clone(), env.device, env.session);
    let ticket = chat.queue(session).expect("first place");
    let text = text.to_owned();
    tokio::spawn(async move {
        chat.send_queued(ticket, device, &text, None, &Channels::default())
            .await
            .map(|_| ())
    })
}

async fn waiting(
    env: &Env,
    text: &str,
    pinned: bool,
) -> (i64, tokio::task::JoinHandle<Result<(), Fault>>) {
    let mark = env.latest().await;
    let (chat, device, session) = (env.chat.clone(), env.other, env.session);
    let ticket = chat.queue(session).expect("waiting place");
    let text = text.to_owned();
    let task = tokio::spawn(async move {
        let model = ModelOverride::new("codex", "gpt-5.4", None, false, None, None)
            .expect("private model choice");
        chat.send_queued(
            ticket,
            device,
            &text,
            pinned.then_some(&model),
            &Channels::default(),
        )
        .await
        .map(|_| ())
    });
    (env.wait_for(mark, "user").await.cursor, task)
}

async fn interrupted(env: &Env, effect: bool) -> (i64, i64) {
    env.fakes.plan("codex", TOKEN_A, "gate");
    let mark = env.latest().await;
    let runs = env.fakes.tuning("codex").len();
    let task = env.send("Finish the original recovery request");
    let user = env.wait_for(mark, "user").await.cursor;
    let turn = env.wait_for(mark, "ai_started").await.cursor;
    wait_runs(env, runs + 1).await;
    if effect {
        chat::recovery::fence(&env.pool, env.session, env.bot, turn, &[7; 32])
            .await
            .expect("pre-dispatch fence");
    }
    task.abort();
    assert!(task.await.expect_err("aborted").is_cancelled());
    env.fakes.assert_stopped("codex", "alpha").await;
    (user, turn)
}

#[tokio::test(flavor = "multi_thread")]
async fn restart_resumes_clean_direct_work_once_with_no_second_user_message() {
    let env = Env::start().await;
    let (user, turn) = interrupted(&env, false).await;
    chat::recover(&env.pool).await.expect("startup");
    chat::recover(&env.pool).await.expect("idempotent startup");
    let mark = env.latest().await;
    assert_eq!(
        env.chat
            .send(
                env.device,
                env.session,
                "must wait",
                None,
                &Channels::default()
            )
            .await,
        Err(Fault::Unavailable)
    );
    env.fakes.plan("codex", TOKEN_A, "reply");
    assert_eq!(env.pass().await, 1);
    let events = env.after(mark).await;
    assert!(!events.iter().any(|event| event.kind == "user"));
    let resumed = events
        .iter()
        .find(|event| event.kind == "ai_started")
        .expect("resumed");
    assert_eq!(
        (resumed.actor_id, resumed.bot_id, resumed.text.as_str()),
        (env.device, env.bot, user.to_string().as_str())
    );
    assert!(
        env.prompt()
            .contains("Finish the original recovery request")
    );
    let prior = env.after(turn).await;
    assert!(
        prior
            .iter()
            .any(|event| event.kind == "ai_failed" && event.text == chat::INTERRUPTED)
    );
    assert_eq!(events.last().expect("ending").kind, "assistant");
    chat::recover(&env.pool).await.expect("another startup");
    assert_eq!(env.pass().await, 0);
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn restart_keeps_queue_order_and_device_without_rerouting_a_private_model_pick() {
    let env = Env::start().await;
    env.fakes.plan("codex", TOKEN_A, "gate");
    let mark = env.latest().await;
    let chat = env.chat.clone();
    let ticket = chat.queue(env.session).expect("head of the socket queue");
    let device = env.device;
    let first = tokio::spawn(async move {
        chat.send_queued(
            ticket,
            device,
            "First recovery message",
            None,
            &Channels::default(),
        )
        .await
    });
    let initial = env.wait_for(mark, "ai_started").await;
    wait_runs(&env, 1).await;
    // A different device cannot steer the first turn. Wait for each durable
    // acceptance before interrupting the process.
    let mut waiting = Vec::new();
    let mut users = Vec::new();
    let mut after = initial.cursor;
    let messages: Vec<String> = (1..chat::MAX_QUEUED - 2)
        .map(|n| format!("Recovery follow-up {n}"))
        .collect();
    let pinned = "For my chosen account only";
    for text in messages.iter().map(String::as_str).chain([pinned]) {
        let text = text.to_owned();
        let (chat, device, session) = (env.chat.clone(), env.other, env.session);
        let ticket = chat.queue(session).expect("queue place");
        let task = tokio::spawn(async move {
            let model =
                ModelOverride::new("codex", "gpt-5.4", Some("high"), false, Some(false), None)
                    .expect("override");
            chat.send_queued(
                ticket,
                device,
                &text,
                (text == pinned).then_some(&model),
                &Channels::default(),
            )
            .await
        });
        let user = env.wait_for(after, "user").await;
        after = user.cursor;
        users.push(user);
        waiting.push(task);
    }
    // Typed node actions are not durably accepted and must never be replayed.
    let chat = env.chat.clone();
    let ticket = chat.queue(env.session).expect("typed action place");
    let device = env.other;
    let action = tokio::spawn(async move {
        chat.send_queued(
            ticket,
            device,
            "/run echo do-not-replay",
            None,
            &Channels::default(),
        )
        .await
    });
    assert!(matches!(env.chat.queue(env.session), Err(Fault::Limited)));
    for task in &waiting {
        task.abort();
    }
    action.abort();
    first.abort();
    assert!(first.await.expect_err("aborted").is_cancelled());
    for task in waiting {
        assert!(task.await.expect_err("aborted queue").is_cancelled());
    }
    assert!(
        action
            .await
            .expect_err("aborted node action")
            .is_cancelled()
    );
    env.fakes.assert_stopped("codex", "alpha").await;
    chat::recover(&env.pool).await.expect("restart");
    env.fakes.plan("codex", TOKEN_A, "reply");
    assert_eq!(env.pass().await, 1);
    assert!(env.prompt().contains("First recovery message"));
    for (user, expected) in users.iter().zip(&messages) {
        let mark = env.latest().await;
        assert_eq!(env.pass().await, 1);
        assert!(env.prompt().contains(expected.as_str()));
        let events = env.after(mark).await;
        let started = events
            .iter()
            .find(|event| event.kind == "ai_started")
            .expect("queued turn");
        assert_eq!(started.actor_id, env.other);
        assert_eq!(started.text, user.cursor.to_string());
        assert!(!events.iter().any(|event| event.kind == "user"));
    }
    assert_eq!(env.pass().await, 0);
    let events = env.after(mark).await;
    assert_eq!(
        events.iter().filter(|event| event.kind == "user").count(),
        messages.len() + 2
    );
    let pinned_user = users.last().expect("pinned message");
    assert!(
        !events
            .iter()
            .any(|e| e.kind == "ai_started" && e.text == pinned_user.cursor.to_string())
    );
    assert!(
        !events
            .iter()
            .any(|event| event.text.contains("do-not-replay"))
    );
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn restart_does_not_resume_a_second_cut_or_a_cancelled_or_revoked_request() {
    for reason in ["twice", "cancelled", "revoked"] {
        let env = Env::start().await;
        let (_, turn) = interrupted(&env, false).await;
        match reason {
            "cancelled" => env
                .chat
                .cancel(env.other, env.session, turn)
                .await
                .expect("Stop"),
            "revoked" => {
                Auth::new(env.pool.clone())
                    .revoke(env.device)
                    .await
                    .expect("revoke");
            }
            _ => {}
        }
        chat::recover(&env.pool).await.expect("restart");
        if reason == "twice" {
            env.fakes.plan("codex", TOKEN_A, "gate");
            let mark = env.latest().await;
            let second = Env::spawn_pass(&env.engine());
            env.wait_for(mark, "ai_started").await;
            wait_runs(&env, 2).await;
            second.abort();
            assert!(second.await.expect_err("second aborted").is_cancelled());
            env.fakes.assert_stopped("codex", "alpha").await;
            chat::recover(&env.pool).await.expect("second restart");
        }
        env.fakes.plan("codex", TOKEN_A, "reply");
        assert_eq!(env.pass().await, 0, "{reason}");
        env.finish().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn withdrawn_messages_stay_settled_after_rewind_undo() {
    let env = Env::start().await;
    env.fakes.plan("codex", TOKEN_A, "gate");
    let mark = env.latest().await;
    let first = head(&env, "The original message");
    let user = env.wait_for(mark, "user").await.cursor;
    env.wait_for(mark, "ai_started").await;
    wait_runs(&env, 1).await;
    let (_, queued) = waiting(&env, "A waiting message", false).await;
    queued.abort();
    assert!(queued.await.expect_err("stopped waiter").is_cancelled());
    first.abort();
    assert!(first.await.expect_err("stopped turn").is_cancelled());
    env.fakes.assert_stopped("codex", "alpha").await;
    sqlx::query("UPDATE croffle.sessions SET lease = NULL, lease_expires = NULL WHERE id = $1")
        .bind(env.session)
        .execute(&env.pool)
        .await
        .expect("stopped process lease");
    let response = env
        .post(
            "/api/chat/rewind",
            &json!({"session_id":env.session,"cursor":user,"seen":env.latest().await}),
        )
        .await;
    assert_eq!(response.status, 200, "{response:?}");
    let rewound: Value = serde_json::from_str(&response.body).expect("rewind response");
    env.post(
        "/api/chat/rewind/undo",
        &json!({"session_id":env.session,"id":rewound["id"]}),
    )
    .await
    .assert_json(200, r#"{"ok":true}"#);
    chat::recover(&env.pool).await.expect("restart");
    assert_eq!(env.pass().await, 0);
    assert_eq!(env.fakes.tuning("codex").len(), 1);
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn refused_and_failed_waiters_are_not_restart_work() {
    for reason in ["refused", "revoked"] {
        let env = Env::start().await;
        env.fakes.plan("codex", TOKEN_A, "gate");
        let first = head(&env, "An active message");
        env.wait_for(0, "ai_started").await;
        wait_runs(&env, 1).await;
        let (_, queued) = waiting(&env, "A message that will not run", false).await;
        if reason == "refused" {
            sqlx::query(
                "UPDATE croffle.sessions SET lease = nextval('croffle.session_leases'), \
                 lease_expires = now() + interval '1 hour' WHERE id = $1",
            )
            .bind(env.session)
            .execute(&env.pool)
            .await
            .expect("another lease");
        } else {
            Auth::new(env.pool.clone())
                .revoke(env.other)
                .await
                .expect("revoke waiting sender");
        }
        env.fakes.open_gate();
        let _ = first.await.expect("active task");
        let result = queued.await.expect("waiting task");
        assert!(result.is_err(), "{reason}: {result:?}");
        chat::recover(&env.pool).await.expect("restart");
        assert_eq!(env.pass().await, 0, "{reason}");
        assert_eq!(env.fakes.tuning("codex").len(), 1);
        env.finish().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn later_started_messages_retire_older_queue_rows_even_at_startup() {
    for stale_at_startup in [false, true] {
        let env = Env::start().await;
        env.fakes.plan("codex", TOKEN_A, "gate");
        let first = head(&env, "The earlier request");
        env.wait_for(0, "ai_started").await;
        wait_runs(&env, 1).await;
        let (old, queued) = waiting(&env, "An older waiting request", false).await;
        queued.abort();
        assert!(queued.await.expect_err("stopped waiter").is_cancelled());
        first.abort();
        assert!(first.await.expect_err("stopped turn").is_cancelled());
        env.fakes.assert_stopped("codex", "alpha").await;
        chat::recover(&env.pool).await.expect("stopped engine");
        sqlx::query(
            "UPDATE croffle.event_records SET restart_state = 'done' \
             WHERE session_id = $1 AND restart_state IN ('pending','notice')",
        )
        .bind(env.session)
        .execute(&env.pool)
        .await
        .expect("previously settled requests");
        if !stale_at_startup {
            sqlx::query(
                "UPDATE croffle.event_records SET restart_state = 'queued', restart_turn = NULL \
                 WHERE cursor = $1",
            )
            .bind(old)
            .execute(&env.pool)
            .await
            .expect("older queue metadata");
        }
        env.fakes.plan("codex", TOKEN_A, "reply");
        env.send("A later request")
            .await
            .expect("later task")
            .expect("later request");
        if !stale_at_startup {
            let state: String = sqlx::query_scalar(
                "SELECT restart_state FROM croffle.event_records WHERE cursor = $1",
            )
            .bind(old)
            .fetch_one(&env.pool)
            .await
            .expect("settled older message");
            assert_eq!(
                state, "done",
                "a later start durably settles older queue rows"
            );
        }
        if stale_at_startup {
            // Recovery must recognize later starts even for messages that
            // predate complete per-message recovery metadata.
            sqlx::query(
                "UPDATE croffle.event_records SET restart_turn = NULL \
                 WHERE session_id = $1 AND kind = 'user' AND cursor > $2",
            )
            .bind(env.session)
            .bind(old)
            .execute(&env.pool)
            .await
            .expect("earlier metadata format");
            sqlx::query(
                "UPDATE croffle.event_records SET restart_state = 'queued', restart_turn = NULL \
                 WHERE cursor = $1",
            )
            .bind(old)
            .execute(&env.pool)
            .await
            .expect("older queue metadata");
        }
        chat::recover(&env.pool).await.expect("restart");
        assert_eq!(env.pass().await, 0);
        assert_eq!(env.fakes.tuning("codex").len(), 2);
        env.finish().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn suspension_settles_live_waiters_before_an_immediate_resume() {
    let env = Env::start().await;
    env.fakes.plan("codex", TOKEN_A, "gate");
    let mark = env.latest().await;
    let first = head(&env, "An interrupted request");
    env.wait_for(mark, "ai_started").await;
    wait_runs(&env, 1).await;
    let (user, queued) = waiting(&env, "A waiting request", false).await;
    let (private, pinned) = waiting(&env, "A private waiting request", true).await;
    // No suspended authentication guard is left in place: the durable
    // settlement must also protect a resume before either task wakes up.
    chat::suspend(&env.pool).await.expect("suspend");
    env.fakes.open_gate();
    let _ = first.await.expect("interrupted task");
    queued.await.expect("waiting task").expect("settled waiter");
    pinned
        .await
        .expect("private task")
        .expect("settled private waiter");
    let events = env.after(mark).await;
    for cursor in [user, private] {
        let started = events
            .iter()
            .position(|event| event.kind == "ai_started" && event.text == cursor.to_string())
            .expect("settled request shown in chat");
        assert_eq!(events[started + 1].kind, "ai_failed");
        assert_eq!(events[started + 1].text, chat::INTERRUPTED);
    }
    assert_eq!(env.fakes.tuning("codex").len(), 1);
    chat::recover(&env.pool).await.expect("later restart");
    assert_eq!(env.pass().await, 0);
    assert_eq!(env.pass().await, 0);
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn suspension_settles_startup_recovery_and_its_waiting_messages() {
    for effect in [false, true] {
        let env = Env::start().await;
        env.fakes.plan("codex", TOKEN_A, "gate");
        let mark = env.latest().await;
        let first = head(&env, "An interrupted request");
        let turn = env.wait_for(mark, "ai_started").await.cursor;
        wait_runs(&env, 1).await;
        let (_, queued) = waiting(&env, "A durable waiting request", false).await;
        if effect {
            chat::recovery::fence(&env.pool, env.session, env.bot, turn, &[7; 32])
                .await
                .expect("effect fence");
        }
        queued.abort();
        assert!(queued.await.expect_err("stopped waiter").is_cancelled());
        first.abort();
        assert!(first.await.expect_err("stopped turn").is_cancelled());
        env.fakes.assert_stopped("codex", "alpha").await;
        chat::recover(&env.pool).await.expect("startup");
        chat::suspend(&env.pool).await.expect("suspended account");
        chat::suspend(&env.pool)
            .await
            .expect("idempotent suspension");
        chat::recover(&env.pool).await.expect("later startup");
        assert_eq!(env.pass().await, 0);
        assert_eq!(env.pass().await, 0);
        assert_eq!(env.fakes.tuning("codex").len(), 1);
        env.finish().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_account_suspended_at_startup_has_no_saved_requests_on_resume() {
    use crate::support::accounts::{self, ACCOUNTS, Device};

    let (harness, fakes) = accounts::start().await;
    let mut owner = Device::owner(&harness).await;
    let member = owner.invite("suspended_member").await;
    let bot = member.bot("A private chat").await;
    let session = bot["session_id"].as_i64().expect("chat");
    let pool = harness.pool.workspace(&member.user);
    let bot_id: i64 = sqlx::query_scalar("SELECT bot_id FROM croffle.sessions WHERE id = $1")
        .bind(session)
        .fetch_one(&pool)
        .await
        .expect("bot");
    harness.server.stop().await;

    let events = Events::new(pool.clone());
    let mut users = Vec::new();
    for state in ["running", "queued", "pending"] {
        let user = events
            .append(
                member.number,
                v1::Event {
                    kind: "user".to_owned(),
                    bot_id,
                    session_id: session,
                    text: format!("An accepted {state} request"),
                    ..Default::default()
                },
            )
            .await
            .expect("accepted message")
            .cursor;
        users.push(user);
        let turn = if state == "running" {
            let turn = events
                .append(
                    member.number,
                    v1::Event {
                        kind: "ai_started".to_owned(),
                        bot_id,
                        session_id: session,
                        text: user.to_string(),
                        ..Default::default()
                    },
                )
                .await
                .expect("interrupted turn")
                .cursor;
            sqlx::query("UPDATE croffle.sessions SET ai_turn = $2 WHERE id = $1")
                .bind(session)
                .bind(turn)
                .execute(&pool)
                .await
                .expect("open turn");
            Some(turn)
        } else {
            None
        };
        sqlx::query(
            "UPDATE croffle.event_records SET restart_state = $2, restart_turn = $3 WHERE cursor = $1",
        )
        .bind(user)
        .bind(state)
        .bind(turn)
        .execute(&pool)
        .await
        .expect("accepted request metadata");
    }
    sqlx::query("UPDATE croffle.users SET suspended = true WHERE id = $1")
        .bind(&member.user)
        .execute(&harness.pool)
        .await
        .expect("persist suspended status");

    let ai = Ai::new(fakes.home()).with_bins(fakes.codex(), fakes.claude());
    let state = AppState::with_ai(harness.pool.clone(), ai.clone());
    state.start_accounts("codex").await.expect("startup");
    let chat = Chat::new(pool.clone(), events.clone(), ai, Hub::default());
    let settled = events.page(0).await.expect("settled chat");
    for user in users {
        let started = settled
            .iter()
            .position(|event| event.kind == "ai_started" && event.text == user.to_string())
            .expect("request ending shown");
        let ending = settled[started + 1..]
            .iter()
            .find(|event| {
                matches!(
                    event.kind.as_str(),
                    "ai_started" | "ai_failed" | "assistant"
                )
            })
            .expect("ending");
        assert_eq!(ending.kind, "ai_failed");
        assert_eq!(ending.text, chat::INTERRUPTED);
    }
    let mark = events.latest().await.expect("settled cursor");
    let server = TestServer::serve(http::router(state), IngressPolicy::default()).await;
    owner.addr = server.addr();
    owner
        .post(
            ACCOUNTS,
            &json!({"op":"suspend","user":member.user,"suspended":false}),
        )
        .await;
    assert_eq!(
        schedule::pass(&chat, &Channels::default())
            .await
            .expect("resume pass"),
        0
    );
    assert!(
        !events
            .page(mark)
            .await
            .expect("resume events")
            .iter()
            .any(|event| event.kind == "ai_started")
    );
    server.stop().await;
    drop(chat);
    drop(events);
    drop(pool);
    accounts::finish_databases(harness.db, harness.pool).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn restart_tells_bot_unknown_without_replaying_its_request_or_allowing_effects() {
    let env = Env::start_in(ApprovalMode::Auto).await;
    // The same API tools use, committed before execution. The process dies
    // after it may have dispatched but before it records any tool outcome.
    interrupted(&env, true).await;
    chat::recover(&env.pool).await.expect("restart");
    env.fakes.plan("codex", TOKEN_A, "tools");
    env.fakes.actions(&[
        "/run echo must-not-run".to_owned(),
        r#"/task {"op":"create","title":"must-not-create"}"#.to_owned(),
    ]);
    let mark = env.latest().await;
    assert_eq!(env.pass().await, 1);
    let prompt = env.prompt();
    assert!(prompt.contains("interrupted-unknown"), "{prompt}");
    assert!(prompt.contains("UNKNOWN"), "{prompt}");
    let answers = env.answers();
    assert_eq!(answers.len(), 2);
    assert!(
        answers
            .iter()
            .all(|(success, text)| !success && text.contains("conflict")),
        "{answers:?}"
    );
    let events = env.after(mark).await;
    assert!(!events.iter().any(|event| matches!(
        event.kind.as_str(),
        "user" | "ai_tool" | "approval_requested"
    )));
    env.fakes.plan("codex", TOKEN_A, "reply");
    chat::recover(&env.pool).await.expect("another restart");
    assert_eq!(env.pass().await, 0);
    env.finish().await;
}
