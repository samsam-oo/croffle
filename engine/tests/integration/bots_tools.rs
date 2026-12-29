//! Permission and refusal cases of the `/bots` calls of an AI turn: the
//! listed bots, the exact recipients and briefs a device approves, denied
//! and ended approvals, revoked sponsors, malformed, self, duplicate,
//! unknown, and over-budget requests, handoffs of other chats, and
//! automatic turns that may neither hand work off nor cancel it, the limits
//! within which a delegated job's turn may, and
//! handoffs decided by their own category of the bot's saved approval
//! policy. Delivery of the handed-off work is left to the handoff tests.
//! Nested in [`super`] for its [`Setup`].

use super::*;

/// Most bytes of one brief.
const MAX_BRIEF: usize = 2048;

/// A chat's bot, session, and running turn.
#[derive(Clone, Copy)]
struct Thread {
    bot: i64,
    session: i64,
    turn: i64,
}

impl Thread {
    fn main(setup: &Setup) -> Self {
        Self {
            bot: setup.bot,
            session: setup.session,
            turn: setup.turn,
        }
    }

    /// The chat of a new bot `name` with a running turn of the device that
    /// answers its `user` message.
    async fn user(setup: &Setup, name: &str) -> Self {
        let (bot, session) = add_bot(setup, name).await;
        let turn = caused(setup, bot, session, "user", "Hand this off.").await;
        Self { bot, session, turn }
    }
}

/// Adds bot `name` with its chat; answers the bot and session IDs.
async fn add_bot(setup: &Setup, name: &str) -> (i64, i64) {
    sqlx::query_as(
        "WITH bot AS (INSERT INTO croffle.bots (name, created_by) \
         VALUES ($1, $2) RETURNING id) \
         INSERT INTO croffle.sessions (bot_id) SELECT id FROM bot \
         RETURNING bot_id, id",
    )
    .bind(name)
    .bind(setup.device.id)
    .fetch_one(setup.pool())
    .await
    .expect("add bot")
}

/// Appends a `kind` event with `text` to `session` of `bot` for the
/// turn's device; answers its cursor.
async fn appended(setup: &Setup, bot: i64, session: i64, kind: &str, text: &str) -> i64 {
    let event = v1::Event {
        kind: kind.to_owned(),
        bot_id: bot,
        session_id: session,
        text: text.to_owned(),
        ..v1::Event::default()
    };
    setup
        .events
        .append(setup.device.id, event)
        .await
        .expect("append event")
        .cursor
}

/// Starts the running turn of `session` caused by a `cause` event with
/// `text`, its `ai_started` naming that event; answers the turn.
async fn caused(setup: &Setup, bot: i64, session: i64, cause: &str, text: &str) -> i64 {
    let cursor = appended(setup, bot, session, cause, text).await;
    let turn = appended(setup, bot, session, "ai_started", &cursor.to_string()).await;
    sqlx::query(
        "UPDATE croffle.sessions SET ai_turn = $2, cancel_requested = false, \
         lease = nextval('croffle.session_leases'), \
         lease_expires = now() + interval '1 hour' WHERE id = $1",
    )
    .bind(session)
    .bind(turn)
    .execute(setup.pool())
    .await
    .expect("lease session");
    turn
}

fn call(request: &Value) -> String {
    format!("/bots {request}")
}

fn parsed(outcome: Result<String, Fault>) -> Result<Value, Fault> {
    outcome.map(|text| serde_json::from_str(&text).expect("JSON bots answer"))
}

/// Runs `request` in `thread` in the background.
fn spawn_in(setup: &Setup, thread: Thread, request: &Value) -> JoinHandle<Result<String, Fault>> {
    let (pool, events, hub) = (
        setup.pool().clone(),
        setup.events.clone(),
        setup.hub.clone(),
    );
    let channels = setup.channels.clone();
    let (device, approval_mode) = (setup.device.id, setup.mode);
    let action = call(request);
    tokio::spawn(async move {
        let context = Context {
            pool: &pool,
            events: &events,
            nodes: &hub,
            channels: &channels,
            device,
            session: thread.session,
            bot: thread.bot,
            turn: thread.turn,
            approval_mode,
            calls: None,
            call: None,
        };
        tools::execute(&context, &Focus::default(), &action)
            .await
            .map(|output| output.text)
    })
}

/// Runs a call of `thread` that must end without asking anyone.
async fn unasked(setup: &Setup, thread: Thread, request: &Value) -> Result<Value, Fault> {
    parsed(finished(spawn_in(setup, thread, request)).await)
}

/// Starts `request` in `thread`; answers the call and its pending approval.
async fn asking(
    setup: &Setup,
    thread: Thread,
    request: &Value,
) -> (JoinHandle<Result<String, Fault>>, i64) {
    let task = spawn_in(setup, thread, request);
    (task, setup.pending(thread.turn, 0).await)
}

/// Runs `request` in `thread` as approved by `decider`; answers the
/// receipt.
async fn approved(setup: &Setup, thread: Thread, request: &Value, decider: i64) -> Value {
    let (task, approval) = asking(setup, thread, request).await;
    assert_eq!(setup.chat.decide(decider, approval, true).await, Ok(None));
    parsed(finished(task).await).expect("handed off")
}

fn send(target: i64, text: &str) -> Value {
    json!({"op": "send", "target": target, "text": text})
}

fn delegate(jobs: &[(i64, &str)]) -> Value {
    let jobs: Vec<Value> = jobs
        .iter()
        .map(|(target, text)| json!({"target": target, "text": text}))
        .collect();
    json!({"op": "delegate", "jobs": jobs})
}

fn status(id: i64) -> Value {
    json!({"op": "status", "id": id})
}

fn cancel(id: i64) -> Value {
    json!({"op": "cancel", "id": id})
}

fn id(receipt: &Value) -> i64 {
    receipt["id"].as_i64().expect("handoff ID")
}

/// Asserts that `text` is the approval of a `mode` handoff of exactly
/// `jobs` (target, name, brief): one first line, then the recipients, each
/// brief last in its block and preceded by its byte length.
fn shows(text: &str, mode: &str, jobs: &[(i64, &str, &str)]) {
    let mut listed = format!("\nrecipients: {}", jobs.len());
    for (target, name, brief) in jobs {
        let name = serde_json::to_string(name).expect("name");
        listed.push_str(&format!(
            "\n\nto: bot {target} {name}\ntext ({} bytes):\n{brief}",
            brief.len()
        ));
    }
    assert!(
        text.starts_with(&format!(
            "/bots {mode} from this chat. Approve only this exact handoff. "
        )),
        "{text}"
    );
    assert!(text.ends_with(&listed), "{listed:?} ends {text:?}");
    assert_eq!(
        text.find('\n'),
        Some(text.len() - listed.len()),
        "one line before the recipients: {text}"
    );
    assert!(
        text[..text.len() - listed.len()]
            .contains("Recipients see only their text, nothing else of this chat."),
        "{text}"
    );
}

async fn requested(setup: &Setup, approval: i64) -> String {
    sqlx::query_scalar("SELECT action FROM croffle.approvals WHERE id = $1")
        .bind(approval)
        .fetch_one(setup.pool())
        .await
        .expect("read approval")
}

/// The session's events of `approval`: kind, approval, actor, and text.
async fn of(setup: &Setup, approval: i64) -> Vec<(String, i64, i64, String)> {
    setup
        .log()
        .await
        .into_iter()
        .filter(|(_, id, _, _)| *id == approval)
        .collect()
}

async fn approvals(setup: &Setup) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM croffle.approvals")
        .fetch_one(setup.pool())
        .await
        .expect("count approvals")
}

/// Stored handoffs and their jobs.
async fn stored(setup: &Setup) -> (i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM croffle.handoffs), \
                (SELECT count(*) FROM croffle.handoff_jobs)",
    )
    .fetch_one(setup.pool())
    .await
    .expect("count handoffs")
}

/// Events stored in any session other than the main one since the turn
/// started: a handoff call itself starts no work elsewhere.
async fn elsewhere(setup: &Setup) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM croffle.events WHERE cursor > $1 AND session_id <> $2")
        .bind(setup.start)
        .bind(setup.session)
        .fetch_one(setup.pool())
        .await
        .expect("count events")
}

/// The receipt of a `mode` handoff of `jobs` (target, name), none started.
fn receipt(id: i64, mode: &str, jobs: &[(i64, &str)]) -> Value {
    let jobs: Vec<Value> = jobs
        .iter()
        .map(|(target, name)| json!({"target": target, "name": name, "state": "pending"}))
        .collect();
    json!({"id": id, "mode": mode, "state": "open", "jobs": jobs})
}

/// The status of a handoff of `jobs` (target, name) in `state`, every job
/// in `job` and none started.
fn unstarted(id: i64, mode: &str, state: &str, job: &str, jobs: &[(i64, &str)]) -> Value {
    let jobs: Vec<Value> = jobs
        .iter()
        .map(|(target, name)| {
            json!({"target": target, "name": name, "state": job, "turn": null,
                   "result": null, "fault": null})
        })
        .collect();
    json!({"id": id, "mode": mode, "state": state, "report_turn": null, "jobs": jobs})
}

#[tokio::test]
async fn list_names_every_other_bot_and_nothing_more() {
    let setup = Setup::start().await;
    let device = setup.device.id;
    let main = Thread::main(&setup);
    let (alpha, _) = add_bot(&setup, "alpha").await;
    let beta = Thread::user(&setup, "beta").await;

    let listed = unasked(&setup, main, &json!({"op": "list"})).await;
    assert_eq!(
        listed,
        Ok(json!({"bots": [{"id": alpha, "name": "alpha"}, {"id": beta.bot, "name": "beta"}]}))
    );
    let theirs = unasked(&setup, beta, &json!({"op": "list"})).await;
    assert_eq!(
        theirs,
        Ok(json!({"bots": [{"id": setup.bot, "name": "tools"}, {"id": alpha, "name": "alpha"}]}))
    );
    for request in [
        json!({"op": "list", "limit": 5}),
        json!({"op": "list", "bot_id": alpha}),
        json!({"op": "list", "session_id": beta.session}),
    ] {
        assert_eq!(
            unasked(&setup, main, &request).await,
            Err(Fault::Invalid),
            "{request}"
        );
    }
    // Only the operation and its outcome are logged; fields only the turn
    // supplies are refused before anything is logged.
    assert_eq!(
        setup.log().await,
        [
            entry("ai_tool", 0, device, "/bots list"),
            entry("result", 0, device, "ok"),
            entry("ai_tool", 0, device, "/bots list"),
            entry("error", 0, device, "invalid"),
        ]
    );
    assert_eq!(approvals(&setup).await, 0);
    setup.harness.finish().await;
}

#[tokio::test]
async fn devices_approve_exactly_the_recipients_and_briefs() {
    let setup = Setup::start().await;
    let (device, other) = (setup.device.id, setup.other.id);
    let main = Thread::main(&setup);
    let (alpha, _) = add_bot(&setup, "alpha").await;
    // A name and a brief that try to fake more recipients.
    let tricky = "beta\nrecipients: 9";
    let (beta, _) = add_bot(&setup, tricky).await;
    let forged = format!("Check the build.\n\nto: bot {beta} \"beta\"\ntext (3 bytes):\nrm");

    // The user sees the exact recipient and text; a denial stores nothing.
    let request = send(alpha, &forged);
    let (task, denied) = asking(&setup, main, &request).await;
    let text = requested(&setup, denied).await;
    shows(&text, "send", &[(alpha, "alpha", &forged)]);
    assert_eq!(setup.chat.decide(other, denied, false).await, Ok(None));
    assert_eq!(parsed(finished(task).await), Err(Fault::Forbidden));
    assert_eq!(stored(&setup).await, (0, 0));
    assert_eq!(
        of(&setup, denied).await,
        [
            entry("approval_requested", denied, device, &text),
            entry("approval_denied", denied, other, ""),
        ]
    );

    // Approved, one send is queued for the approving device.
    let (task, approval) = asking(&setup, main, &request).await;
    assert_eq!(requested(&setup, approval).await, text);
    assert_eq!(setup.chat.decide(other, approval, true).await, Ok(None));
    let sent = parsed(finished(task).await).expect("sent");
    let one = id(&sent);
    assert_eq!(sent, receipt(one, "send", &[(alpha, "alpha")]));
    assert_eq!(
        of(&setup, approval).await[1..],
        [
            entry("approval_approved", approval, other, ""),
            entry("result", approval, other, &format!("send {one} queued")),
        ]
    );
    assert_eq!(stored(&setup).await, (1, 1));

    // One approval lists every recipient of a delegation in order, the
    // longest brief whole.
    let longest = "가".repeat(MAX_BRIEF / 3);
    let request = delegate(&[(beta, "Summarize the logs."), (alpha, &longest)]);
    let (task, approval) = asking(&setup, main, &request).await;
    shows(
        &requested(&setup, approval).await,
        "delegate",
        &[
            (beta, tricky, "Summarize the logs."),
            (alpha, "alpha", &longest),
        ],
    );
    assert_eq!(setup.chat.decide(device, approval, true).await, Ok(None));
    let delegated = parsed(finished(task).await).expect("delegated");
    let two = id(&delegated);
    let jobs = [(beta, tricky), (alpha, "alpha")];
    assert_eq!(delegated, receipt(two, "delegate", &jobs));
    assert_eq!(
        of(&setup, approval).await.last(),
        Some(&entry(
            "result",
            approval,
            device,
            &format!("delegate {two} queued")
        ))
    );
    assert_eq!(stored(&setup).await, (2, 3));
    assert_eq!(
        unasked(&setup, main, &status(two)).await,
        Ok(unstarted(two, "delegate", "open", "pending", &jobs))
    );
    assert_eq!(
        unasked(&setup, main, &status(one)).await,
        Ok(unstarted(
            one,
            "send",
            "open",
            "pending",
            &[(alpha, "alpha")]
        ))
    );
    assert_eq!(elsewhere(&setup).await, 0, "the call itself starts nothing");
    setup.harness.finish().await;
}

#[tokio::test]
async fn ended_turns_and_revoked_sponsors_keep_nothing() {
    let setup = Setup::start().await;
    let (device, other) = (setup.device.id, setup.other.id);
    let main = Thread::main(&setup);
    let (alpha, _) = add_bot(&setup, "alpha").await;
    let (beta, _) = add_bot(&setup, "beta").await;

    // A turn that ends while the approval waits queues nothing, also once
    // the approval is decided.
    let (task, expired) = asking(&setup, main, &send(alpha, "Ping.")).await;
    setup.update(setup.turn, true, HOUR).await;
    assert_eq!(parsed(finished(task).await), Err(Fault::Conflict));
    setup.expire(setup.turn).await;
    assert_eq!(setup.approval(expired).await.0, "denied");
    assert_eq!(stored(&setup).await, (0, 0));
    setup.update(setup.turn, false, HOUR).await;

    // A turn that no longer runs asks nothing and changes nothing.
    let kept = id(&approved(&setup, main, &send(alpha, "Kept."), device).await);
    let asked = approvals(&setup).await;
    let stale = Thread {
        turn: setup.turn + 1000,
        ..main
    };
    for request in [
        send(beta, "Stale."),
        delegate(&[(alpha, "Stale."), (beta, "Stale.")]),
        json!({"op": "list"}),
        status(kept),
        cancel(kept),
    ] {
        assert_eq!(
            unasked(&setup, stale, &request).await,
            Err(Fault::Conflict),
            "{request}"
        );
    }
    setup.update(setup.turn, false, -1.0).await;
    assert_eq!(
        unasked(&setup, main, &send(beta, "Lapsed.")).await,
        Err(Fault::Conflict),
        "an expired lease"
    );
    setup.update(setup.turn, false, HOUR).await;
    assert_eq!(approvals(&setup).await, asked);
    assert_eq!(stored(&setup).await, (1, 1));

    // Revoking the approving device drops only its outstanding handoffs.
    let request = delegate(&[(alpha, "Check A."), (beta, "Check B.")]);
    let theirs = id(&approved(&setup, main, &request, other).await);
    assert_eq!(stored(&setup).await, (2, 3));
    Auth::new(setup.pool().clone())
        .revoke(other)
        .await
        .expect("revoke the approving device");
    assert_eq!(stored(&setup).await, (1, 1));
    for request in [status(theirs), cancel(theirs)] {
        assert_eq!(
            unasked(&setup, main, &request).await,
            Err(Fault::Invalid),
            "{request}"
        );
    }
    assert_eq!(
        unasked(&setup, main, &status(kept)).await,
        Ok(unstarted(
            kept,
            "send",
            "open",
            "pending",
            &[(alpha, "alpha")]
        ))
    );

    // A revoked turn device hands off nothing more.
    Auth::new(setup.pool().clone())
        .revoke(device)
        .await
        .expect("revoke the turn's device");
    for request in [send(beta, "After revocation."), json!({"op": "list"})] {
        assert_eq!(
            unasked(&setup, main, &request).await,
            Err(Fault::Unauthorized),
            "{request}"
        );
    }
    assert_eq!(stored(&setup).await, (0, 0));
    setup.harness.finish().await;
}

#[tokio::test]
async fn malformed_self_duplicate_unknown_and_over_budget_ask_nothing() {
    let setup = Setup::start().await;
    let device = setup.device.id;
    let main = Thread::main(&setup);
    let mut targets = Vec::new();
    for name in ["a", "b", "c", "d", "e"] {
        targets.push(add_bot(&setup, name).await.0);
    }
    let [a, b, c, d, e] = <[i64; 5]>::try_from(targets).expect("five bots");
    let unknown = e + 1000;
    let me = setup.bot;
    // A bot without a chat of its own cannot take work.
    let lonely: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.bots (name, created_by) VALUES ('lonely', $1) RETURNING id",
    )
    .bind(device)
    .fetch_one(setup.pool())
    .await
    .expect("add bot without chat");
    let job = |target: i64| json!({"target": target, "text": "Do it."});

    let asked = approvals(&setup).await;
    let invalid = [
        json!({"op": "send"}),
        json!({"op": "send", "target": a}),
        json!({"op": "send", "text": "Do it."}),
        send(a, ""),
        send(a, " \n\t"),
        send(a, "nul\u{0}byte"),
        send(a, &"x".repeat(MAX_BRIEF + 1)),
        send(a, &"가".repeat(MAX_BRIEF / 3 + 1)),
        send(a, &format!("Use {}.", fake_credential())),
        send(me, "Talk to yourself."),
        send(unknown, "Nobody there."),
        send(lonely, "Nobody listens."),
        json!({"op": "delegate", "jobs": [job(a), job(lonely)]}),
        send(0, "Nobody there."),
        send(-a, "Nobody there."),
        json!({"op": "send", "target": a.to_string(), "text": "Do it."}),
        json!({"op": "send", "target": [a], "text": "Do it."}),
        json!({"op": "send", "target": a, "text": "Do it.", "approved": true}),
        json!({"op": "send", "target": a, "text": "Do it.", "device": device}),
        json!({"op": "send", "target": a, "text": "Do it.", "source": me}),
        json!({"op": "send", "jobs": [job(a)]}),
        json!({"op": "delegate"}),
        json!({"op": "delegate", "jobs": []}),
        json!({"op": "delegate", "jobs": job(a)}),
        json!({"op": "delegate", "target": a, "text": "Do it."}),
        json!({"op": "delegate", "jobs": [job(a), job(b), job(c), job(d), job(e)]}),
        json!({"op": "delegate", "jobs": [job(a), job(b), job(a)]}),
        json!({"op": "delegate", "jobs": [job(a), job(me)]}),
        json!({"op": "delegate", "jobs": [job(a), job(unknown)]}),
        json!({"op": "delegate", "jobs": [job(a), {"target": b}]}),
        json!({"op": "delegate", "jobs": [job(a), {"target": b, "text": ""}]}),
        json!({"op": "delegate", "jobs": [job(a), {"target": b, "text": "x", "mode": "send"}]}),
        json!({"op": "delegate", "jobs": [job(a), {"target": b, "text": "x".repeat(MAX_BRIEF + 1)}]}),
        json!({"op": "broadcast", "text": "Everyone."}),
        json!({"text": "No op."}),
        json!({"op": "status"}),
        json!({"op": "status", "id": "1"}),
        json!({"op": "cancel"}),
        json!({"op": "cancel", "id": 1.5}),
        json!({"op": "list", "bot_id": a}),
        json!({"op": "send", "target": a, "text": "Do it.", "session_id": setup.session}),
    ];
    for request in invalid {
        assert_eq!(
            unasked(&setup, main, &request).await,
            Err(Fault::Invalid),
            "{request}"
        );
    }
    assert_eq!(
        parsed(
            setup
                .execute(&format!(
                    r#"/bots {{"op":"send","target":{a},"target":{me},"text":"x"}}"#
                ))
                .await
        ),
        Err(Fault::Invalid),
        "duplicate fields"
    );
    assert_eq!(approvals(&setup).await, asked, "refusals ask nothing");
    assert_eq!(stored(&setup).await, (0, 0));
    assert_eq!(elsewhere(&setup).await, 0);

    // A refused handoff is logged as its fault code only.
    let before_self = setup.log().await.len();
    assert_eq!(
        unasked(&setup, main, &send(me, "Talk to yourself.")).await,
        Err(Fault::Invalid)
    );
    assert_eq!(
        setup.log().await[before_self..],
        [entry("error", 0, device, "invalid")]
    );

    // At most four open handoffs per chat; a cancelled one frees a place.
    let mut open = Vec::new();
    for target in [a, b, c, d] {
        open.push(id(&approved(
            &setup,
            main,
            &send(target, "Queue it."),
            device,
        )
        .await));
    }
    let asked = approvals(&setup).await;
    assert_eq!(
        unasked(&setup, main, &send(e, "One too many.")).await,
        Err(Fault::Limited)
    );
    assert_eq!(
        unasked(&setup, main, &delegate(&[(e, "Too many.")])).await,
        Err(Fault::Limited)
    );
    assert_eq!(approvals(&setup).await, asked);
    assert_eq!(stored(&setup).await, (4, 4));
    assert_eq!(
        unasked(&setup, main, &cancel(open[0])).await,
        Ok(json!({"id": open[0], "cancelled": true}))
    );
    let freed = approved(&setup, main, &send(e, "Now it fits."), device).await;
    assert_eq!(freed, receipt(id(&freed), "send", &[(e, "e")]));
    setup.harness.finish().await;
}

#[tokio::test]
async fn status_and_cancel_stay_in_their_chat() {
    let setup = Setup::start().await;
    let device = setup.device.id;
    let main = Thread::main(&setup);
    let (alpha, _) = add_bot(&setup, "alpha").await;
    let second = Thread::user(&setup, "second").await;
    let jobs = [(alpha, "alpha"), (setup.bot, "tools")];
    let request = delegate(&[(alpha, "Check A."), (setup.bot, "Check tools.")]);
    let foreign = id(&approved(&setup, second, &request, device).await);
    let mine = id(&approved(&setup, main, &send(alpha, "Mine."), device).await);

    // Another chat's handoff is neither shown nor cancelled here.
    for request in [
        status(foreign),
        cancel(foreign),
        status(foreign + 1000),
        cancel(foreign + 1000),
    ] {
        assert_eq!(
            unasked(&setup, main, &request).await,
            Err(Fault::Invalid),
            "{request}"
        );
    }
    for request in [status(mine), cancel(mine)] {
        assert_eq!(
            unasked(&setup, second, &request).await,
            Err(Fault::Invalid),
            "{request}"
        );
    }
    assert_eq!(
        unasked(&setup, second, &status(foreign)).await,
        Ok(unstarted(foreign, "delegate", "open", "pending", &jobs))
    );

    // Its own chat cancels it once; again answers the same.
    for _ in 0..2 {
        assert_eq!(
            unasked(&setup, second, &cancel(foreign)).await,
            Ok(json!({"id": foreign, "cancelled": true}))
        );
    }
    assert_eq!(
        unasked(&setup, second, &status(foreign)).await,
        Ok(unstarted(
            foreign,
            "delegate",
            "cancelled",
            "cancelled",
            &jobs
        ))
    );
    assert_eq!(
        unasked(&setup, main, &status(mine)).await,
        Ok(unstarted(
            mine,
            "send",
            "open",
            "pending",
            &[(alpha, "alpha")]
        ))
    );
    let tail: Vec<_> = setup.log().await.into_iter().rev().take(2).collect();
    assert_eq!(
        tail,
        [
            entry("result", 0, device, "ok"),
            entry("ai_tool", 0, device, "/bots status"),
        ]
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn automatic_turns_neither_hand_off_nor_cancel() {
    let setup = Setup::start().await;
    let device = setup.device.id;
    let (alpha, _) = add_bot(&setup, "alpha").await;
    let (beta, _) = add_bot(&setup, "beta").await;
    let kept = id(&approved(&setup, Thread::main(&setup), &send(alpha, "Kept."), device).await);
    let (bot, session) = (setup.bot, setup.session);
    let other = setup.other.id;

    // Turns that answer a schedule, a reminder, another bot, delegated
    // work, or a report may only read.
    for cause in [
        "scheduled",
        "check_back",
        "bot_message",
        "assignment",
        "report",
    ] {
        let turn = caused(&setup, bot, session, cause, "Hand off more work.").await;
        let automatic = Thread {
            turn,
            ..Thread::main(&setup)
        };
        let asked = approvals(&setup).await;
        for request in [
            send(beta, "Nested."),
            delegate(&[(alpha, "Nested."), (beta, "Nested.")]),
            cancel(kept),
        ] {
            assert_eq!(
                unasked(&setup, automatic, &request).await,
                Err(Fault::Forbidden),
                "{cause}: {request}"
            );
        }
        assert_eq!(approvals(&setup).await, asked, "{cause}");
        let refusals: Vec<_> = setup.log().await.into_iter().rev().take(3).collect();
        assert_eq!(
            refusals,
            [
                entry("error", 0, device, "forbidden"),
                entry("ai_tool", 0, device, "/bots cancel"),
                entry("error", 0, device, "forbidden"),
            ],
            "{cause}"
        );
        assert_eq!(stored(&setup).await, (1, 1), "{cause}");
        assert_eq!(
            unasked(&setup, automatic, &status(kept)).await,
            Ok(unstarted(
                kept,
                "send",
                "open",
                "pending",
                &[(alpha, "alpha")]
            )),
            "{cause}"
        );
        let listed = unasked(&setup, automatic, &json!({"op": "list"}))
            .await
            .expect("list");
        assert_eq!(listed["bots"].as_array().map(Vec::len), Some(2), "{cause}");
    }
    assert_eq!(elsewhere(&setup).await, 0);

    // Another device's message does not make it the turn device's own.
    let foreign = v1::Event {
        kind: "user".to_owned(),
        bot_id: bot,
        session_id: session,
        text: "Send it.".to_owned(),
        ..v1::Event::default()
    };
    let foreign = setup
        .events
        .append(other, foreign)
        .await
        .expect("append message")
        .cursor;
    let turn = appended(&setup, bot, session, "ai_started", &foreign.to_string()).await;
    setup.update(turn, false, HOUR).await;
    let borrowed = Thread {
        turn,
        ..Thread::main(&setup)
    };
    assert_eq!(
        unasked(&setup, borrowed, &cancel(kept)).await,
        Err(Fault::Forbidden)
    );

    // A turn the user started again may.
    let turn = caused(&setup, bot, session, "user", "Cancel it.").await;
    let ordinary = Thread {
        turn,
        ..Thread::main(&setup)
    };
    assert_eq!(
        unasked(&setup, ordinary, &cancel(kept)).await,
        Ok(json!({"id": kept, "cancelled": true}))
    );
    setup.harness.finish().await;
}

/// A stored `delegate` with one job that runs: the job's turn as the
/// [`Thread`] that may hand it on.
#[derive(Clone, Copy)]
struct Level {
    root: i64,
    handoff: i64,
    job: i64,
    depth: i16,
    thread: Thread,
}

/// Stores a handoff of `mode` from `source` to a new bot `name`, below
/// `parent` if there is one, and starts its job's turn.
async fn level(
    setup: &Setup,
    mode: &str,
    source: Thread,
    parent: Option<Level>,
    name: &str,
) -> Level {
    let (bot, session) = add_bot(setup, name).await;
    let cause = if mode == "send" {
        "bot_message"
    } else {
        "assignment"
    };
    let turn = caused(setup, bot, session, cause, "Work on this.").await;
    let depth = parent.map_or(1, |parent| parent.depth + 1);
    let handoff: i64 = sqlx::query_scalar(
        "WITH a AS (INSERT INTO croffle.approvals \
             (session_id, requested_by, action, ai_turn, state, decided_by, decided_at) \
             VALUES ($2, $5, '/bots', $4, 'approved', $5, now()) RETURNING id) \
         INSERT INTO croffle.handoffs (mode, session_id, bot_id, source_turn, device_id, \
             approval_id, root_id, parent_job, depth) \
         SELECT $1, $2, $3, $4, $5, a.id, $6, $7, $8 FROM a RETURNING id",
    )
    .bind(mode)
    .bind(source.session)
    .bind(source.bot)
    .bind(source.turn)
    .bind(setup.device.id)
    .bind(parent.map(|parent| parent.root))
    .bind(parent.map(|parent| parent.job))
    .bind(depth)
    .fetch_one(setup.pool())
    .await
    .expect("store handoff");
    let job = sqlx::query_scalar(
        "INSERT INTO croffle.handoff_jobs \
             (handoff_id, position, bot_id, session_id, brief, state, turn) \
         VALUES ($1, 1, $2, $3, 'Work on this.', 'running', $4) RETURNING id",
    )
    .bind(handoff)
    .bind(bot)
    .bind(session)
    .bind(turn)
    .fetch_one(setup.pool())
    .await
    .expect("store job");
    Level {
        root: parent.map_or(handoff, |parent| parent.root),
        handoff,
        job,
        depth,
        thread: Thread { bot, session, turn },
    }
}

/// The turn of a delegated job may delegate again, down to the fourth level
/// and never to a bot the work came through; it cancels only what it handed
/// on, and sends nothing. The recipient of a `send` may do none of it.
#[tokio::test]
async fn a_delegated_job_hands_on_within_its_chain_and_depth() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let main = Thread::main(&setup);
    let (spare, _) = add_bot(&setup, "spare").await;
    let first = level(&setup, "delegate", main, None, "first").await;
    let second = level(&setup, "delegate", first.thread, Some(first), "second").await;
    let third = level(&setup, "delegate", second.thread, Some(second), "third").await;
    let fourth = level(&setup, "delegate", third.thread, Some(third), "fourth").await;

    let before = stored(&setup).await;
    for target in [main.bot, first.thread.bot, second.thread.bot] {
        assert_eq!(
            unasked(&setup, second.thread, &delegate(&[(target, "Back.")])).await,
            Err(Fault::Invalid),
            "a bot the work came through"
        );
    }
    assert_eq!(
        unasked(&setup, fourth.thread, &delegate(&[(spare, "Deeper.")])).await,
        Err(Fault::Limited),
        "a fifth level"
    );
    for request in [send(spare, "Hi."), cancel(second.handoff)] {
        assert_eq!(
            unasked(&setup, second.thread, &request).await,
            Err(if request["op"] == "send" {
                Fault::Forbidden
            } else {
                Fault::Invalid
            }),
            "{request}"
        );
    }
    assert_eq!(stored(&setup).await, before);

    let own = unasked(&setup, third.thread, &delegate(&[(spare, "Fourth level.")]))
        .await
        .expect("the last level");
    let place: (i64, i64, i16) =
        sqlx::query_as("SELECT root_id, parent_job, depth FROM croffle.handoffs WHERE id = $1")
            .bind(id(&own))
            .fetch_one(setup.pool())
            .await
            .expect("read place");
    assert_eq!(place, (first.root, third.job, 4));
    assert_eq!(
        unasked(&setup, third.thread, &cancel(id(&own))).await,
        Ok(json!({"id": id(&own), "cancelled": true}))
    );

    // What the chat's user asked for earlier is not the job's to cancel.
    let turn = appended(
        &setup,
        third.thread.bot,
        third.thread.session,
        "user",
        "Mine.",
    )
    .await;
    let users = Thread {
        turn,
        ..third.thread
    };
    let users = level(&setup, "delegate", users, None, "helper").await;
    assert_eq!(
        unasked(&setup, third.thread, &cancel(users.handoff)).await,
        Err(Fault::Forbidden)
    );

    // Once the first delegation is cancelled, nothing is handed on below it.
    assert_eq!(
        unasked(&setup, main, &cancel(first.handoff)).await,
        Ok(json!({"id": first.handoff, "cancelled": true}))
    );
    let open: Vec<i64> = sqlx::query_scalar("SELECT id FROM croffle.handoffs WHERE state = 'open'")
        .fetch_all(setup.pool())
        .await
        .expect("read open handoffs");
    assert_eq!(open, [users.handoff]);
    assert_eq!(
        unasked(&setup, third.thread, &delegate(&[(spare, "Too late.")])).await,
        Err(Fault::Conflict)
    );

    let message = level(&setup, "send", main, None, "reader").await;
    for request in [
        delegate(&[(spare, "On.")]),
        send(spare, "On."),
        cancel(message.handoff),
    ] {
        assert_eq!(
            unasked(&setup, message.thread, &request).await,
            Err(Fault::Forbidden),
            "{request}"
        );
    }
    setup.harness.finish().await;
}

/// A tree takes at most 24 jobs, ended ones included, also when two of its
/// jobs hand on work at the same moment.
#[tokio::test]
async fn jobs_of_one_tree_are_counted_across_concurrent_delegations() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let main = Thread::main(&setup);
    let (alpha, _) = add_bot(&setup, "alpha").await;
    let (beta, _) = add_bot(&setup, "beta").await;
    let root = level(&setup, "delegate", main, None, "root").await;
    let one = level(&setup, "delegate", root.thread, Some(root), "one").await;
    let two = level(&setup, "delegate", root.thread, Some(root), "two").await;
    // With the three above, 22 jobs.
    for _ in 0..19 {
        let bots = "WITH a AS (INSERT INTO croffle.approvals \
                 (session_id, requested_by, action, ai_turn, state, decided_by, decided_at) \
                 VALUES ($1, $2, '/bots', $3, 'approved', $2, now()) RETURNING id), \
             h AS (INSERT INTO croffle.handoffs (mode, session_id, bot_id, source_turn, \
                 device_id, approval_id, root_id, parent_job, depth, state) \
                 SELECT 'delegate', $1, $4, $3, $2, a.id, $5, $6, 2, 'cancelled' FROM a \
                 RETURNING id) \
             INSERT INTO croffle.handoff_jobs \
                 (handoff_id, position, bot_id, session_id, brief, state, ended_at) \
             SELECT h.id, 1, s.bot_id, s.id, 'Gone.', 'cancelled', now() \
             FROM h, croffle.sessions s WHERE s.bot_id = $7";
        sqlx::query(bots)
            .bind(root.thread.session)
            .bind(setup.device.id)
            .bind(root.thread.turn)
            .bind(root.thread.bot)
            .bind(root.root)
            .bind(root.job)
            .bind(alpha)
            .execute(setup.pool())
            .await
            .expect("store ended work");
    }
    assert_eq!(stored(&setup).await.1, 22);

    // Both have passed the early check when they wait for the tree.
    let mut held = setup.pool().begin().await.expect("begin");
    sqlx::query("SELECT 1 FROM croffle.handoffs WHERE id = $1 FOR UPDATE")
        .bind(root.root)
        .execute(&mut *held)
        .await
        .expect("hold the tree");
    let request = delegate(&[(alpha, "Half."), (beta, "Half.")]);
    let calls = [one, two].map(|level| spawn_in(&setup, level.thread, &request));
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity \
             WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .fetch_one(setup.pool())
        .await
        .expect("read waits");
        if waiting == 2 {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "{waiting} wait");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    held.commit().await.expect("free the tree");
    let mut outcomes = Vec::new();
    for call in calls {
        outcomes.push(parsed(finished(call).await).map(drop));
    }
    outcomes.sort_by_key(Result::is_err);
    assert_eq!(outcomes, [Ok(()), Err(Fault::Limited)]);
    assert_eq!(stored(&setup).await.1, 24);
    setup.harness.finish().await;
}

#[tokio::test]
async fn automatic_mode_queues_without_asking_and_keeps_every_boundary() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let device = setup.device.id;
    let main = Thread::main(&setup);
    let (alpha, _) = add_bot(&setup, "alpha").await;
    let (beta, _) = add_bot(&setup, "beta").await;

    // The handoff is stored at once, recorded as approved by the turn's
    // device with the text a device would have seen.
    let request = delegate(&[(alpha, "Check A."), (beta, "Check B.")]);
    let delegated = unasked(&setup, main, &request).await.expect("delegated");
    let handoff = id(&delegated);
    assert_eq!(
        delegated,
        receipt(handoff, "delegate", &[(alpha, "alpha"), (beta, "beta")])
    );
    let (state, decided_by, action, turn): (String, Option<i64>, String, Option<i64>) =
        sqlx::query_as(
            "SELECT state, decided_by, action, ai_turn FROM croffle.approvals \
             ORDER BY id DESC LIMIT 1",
        )
        .fetch_one(setup.pool())
        .await
        .expect("read approval");
    assert_eq!(
        (state.as_str(), decided_by, turn),
        ("approved", Some(device), Some(setup.turn))
    );
    shows(
        &action,
        "delegate",
        &[(alpha, "alpha", "Check A."), (beta, "beta", "Check B.")],
    );

    // Refusals still hold.
    let asked = approvals(&setup).await;
    for (request, fault) in [
        (send(setup.bot, "Myself."), Fault::Invalid),
        (
            delegate(&[(alpha, "Twice."), (alpha, "Twice.")]),
            Fault::Invalid,
        ),
        (send(beta + 1000, "Nobody."), Fault::Invalid),
        (send(alpha, &"x".repeat(MAX_BRIEF + 1)), Fault::Invalid),
    ] {
        assert_eq!(
            unasked(&setup, main, &request).await,
            Err(fault),
            "{request}"
        );
    }
    let turn = caused(&setup, setup.bot, setup.session, "report", "All done.").await;
    let automatic = Thread { turn, ..main };
    assert_eq!(
        unasked(&setup, automatic, &send(alpha, "Nested.")).await,
        Err(Fault::Forbidden)
    );
    assert_eq!(
        unasked(&setup, automatic, &cancel(handoff)).await,
        Err(Fault::Forbidden)
    );
    assert_eq!(approvals(&setup).await, asked);
    assert_eq!(stored(&setup).await, (1, 2));

    let kinds: Vec<String> = setup
        .log()
        .await
        .into_iter()
        .filter(|(kind, ..)| kind.starts_with("approval_"))
        .map(|(kind, ..)| kind)
        .collect();
    assert_eq!(kinds, Vec::<String>::new(), "no approval is requested");
    assert_eq!(
        setup.log().await[..2],
        [
            entry("ai_tool", 0, device, "/bots delegate"),
            entry("result", 0, device, "ok"),
        ]
    );

    // Revoking the turn's device, the recorded sponsor, drops it.
    Auth::new(setup.pool().clone())
        .revoke(device)
        .await
        .expect("revoke");
    assert_eq!(stored(&setup).await, (0, 0));
    setup.harness.finish().await;
}

/// Over the manual fallback, a bot whose saved policy keeps every category
/// but handoffs manual queues its handoff at once; a bot without a policy
/// still asks, and an automatic turn still neither hands off nor cancels.
#[tokio::test]
async fn handoffs_follow_their_own_category_of_the_bots_policy() {
    let setup = Setup::start().await;
    let other = setup.other.id;
    let main = Thread::main(&setup);
    let (alpha, _) = add_bot(&setup, "alpha").await;
    let manual = [
        "commands",
        "computer",
        "channels",
        "soul",
        "skills",
        "schedules",
        "mcp",
        "mcp_setup",
    ];
    setup.store_approvals(setup.bot, &manual).await;
    let sent = unasked(&setup, main, &send(alpha, "Check A."))
        .await
        .expect("queued");
    let kept = id(&sent);
    assert_eq!(sent, receipt(kept, "send", &[(alpha, "alpha")]));

    let beta = Thread::user(&setup, "beta").await;
    let (task, denied) = asking(&setup, beta, &send(alpha, "Check B.")).await;
    assert_eq!(setup.chat.decide(other, denied, false).await, Ok(None));
    assert_eq!(parsed(finished(task).await), Err(Fault::Forbidden));

    let turn = caused(&setup, setup.bot, setup.session, "check_back", "More.").await;
    let automatic = Thread { turn, ..main };
    let asked = approvals(&setup).await;
    for request in [send(alpha, "Nested."), cancel(kept)] {
        assert_eq!(
            unasked(&setup, automatic, &request).await,
            Err(Fault::Forbidden),
            "{request}"
        );
    }
    assert_eq!(approvals(&setup).await, asked);
    assert_eq!(stored(&setup).await, (1, 1));
    setup.harness.finish().await;
}
