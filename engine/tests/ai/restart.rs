//! Restart in the middle of a real fake-provider turn, preserving accepted
//! messages rather than synthesizing a second user command from history.

use super::*;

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
