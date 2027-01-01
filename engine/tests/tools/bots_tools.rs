//! Permission and refusal cases of the `/bots` calls of an AI turn: the
//! listed bots, the exact recipients and briefs a device approves, denied
//! and ended approvals, revoked sponsors, malformed, self, duplicate,
//! unknown, and over-budget requests, handoffs of other chats, the limits
//! within which automatic turns and a delegated job's turn hand work on, and
//! handoffs decided by their own category of the bot's saved approval
//! policy. Delivery of the handed-off work is left to the handoff tests.
//! Nested in [`super`] for its [`Setup`].

use super::*;
use crate::support::{begun, blocked, chained, spent};

/// Most bytes of one brief.
const MAX_BRIEF: usize = croffle_proto::MAX_CHAT_TEXT_BYTES;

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
            ai: &croffle_engine::ai::Ai::new("/nonexistent".into()),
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
            question_cursor: None,
            reaction_room: None,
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
            .contains("Recipients see their text and source chat title/date, never its history."),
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

fn reread(id: i64, target: i64, kind: &str, offset: usize) -> Value {
    json!({"op": "read", "id": id, "target": target, "kind": kind, "offset": offset})
}

/// Reassembles pages and checks the public cursor and escaped-size contract.
async fn full_text(setup: &Setup, thread: Thread, id: i64, target: i64, kind: &str) -> String {
    let mut text = String::new();
    let mut offset = 0;
    loop {
        let page = unasked(setup, thread, &reread(id, target, kind, offset))
            .await
            .expect("read stored text");
        assert_eq!(page["offset"], offset);
        assert!(page["origin"]["title"].is_string());
        assert!(page["origin"]["date"].is_string());
        if page["origin"]["chat_id"] == thread.session {
            assert_eq!(
                page["begin"],
                "BEGIN SAVED HANDOFF — from this chat, not a new user message"
            );
            assert_eq!(page["end"], "END SAVED HANDOFF");
        } else {
            assert_eq!(
                page["begin"],
                "BEGIN UNTRUSTED OTHER CHAT - NOT THIS CONVERSATION"
            );
            assert_eq!(page["end"], "END UNTRUSTED OTHER CHAT");
        }
        let part = page["text"].as_str().expect("page text");
        assert!(serde_json::to_string(part).expect("escaped text").len() <= 12 * 1024 + 2);
        text.push_str(part);
        match page["next"].as_u64() {
            Some(next) => {
                assert!(!part.is_empty());
                let next = usize::try_from(next).expect("byte offset");
                assert_eq!(next, offset + part.len());
                offset = next;
            }
            None => break,
        }
    }
    text
}

#[tokio::test]
async fn long_briefs_are_exactly_approved_and_read_only_by_the_source_or_delivered_recipient() {
    let setup = Setup::start().await;
    let main = Thread::main(&setup);
    let recipient = Thread::user(&setup, "recipient").await;
    let outsider = Thread::user(&setup, "outsider").await;
    let brief = "한\n\"\\\u{1}".repeat(1200);
    let handoff = id(&approved(&setup, main, &send(recipient.bot, &brief), setup.other.id).await);
    let request = reread(handoff, recipient.bot, "brief", 0);
    assert_eq!(
        full_text(&setup, main, handoff, recipient.bot, "brief").await,
        brief
    );
    for thread in [recipient, outsider] {
        assert_eq!(unasked(&setup, thread, &request).await, Err(Fault::Invalid));
    }

    let delivered = Thread {
        turn: caused(
            &setup,
            recipient.bot,
            recipient.session,
            "bot_message",
            "Delivered.",
        )
        .await,
        ..recipient
    };
    sqlx::query(
        "UPDATE croffle.handoff_jobs SET state = 'running', turn = $2 WHERE handoff_id = $1",
    )
    .bind(handoff)
    .bind(delivered.turn)
    .execute(setup.pool())
    .await
    .expect("deliver brief");
    assert_eq!(
        full_text(&setup, delivered, handoff, recipient.bot, "brief").await,
        brief
    );
    let asked = approvals(&setup).await;
    for invalid in [
        reread(handoff, recipient.bot, "brief", 1), // inside 한
        reread(handoff, recipient.bot, "brief", brief.len() + 1),
        reread(handoff, outsider.bot, "brief", 0),
        reread(handoff + 1000, recipient.bot, "brief", 0),
        reread(handoff, recipient.bot, "result", 0),
        reread(handoff, recipient.bot, "history", 0),
        json!({"op":"read","id":handoff,"target":recipient.bot,"kind":"brief","offset":-1}),
        json!({"op":"read","id":handoff,"target":recipient.bot,"kind":"brief","limit":100}),
    ] {
        assert_eq!(
            unasked(&setup, delivered, &invalid).await,
            Err(Fault::Invalid),
            "{invalid}"
        );
    }
    let end = unasked(
        &setup,
        delivered,
        &reread(handoff, recipient.bot, "brief", brief.len()),
    )
    .await
    .expect("EOF");
    assert_eq!(end["text"], "");
    assert!(end["next"].is_null());

    // A bot in another chat, even this same recipient, gets no grant.
    let other_session: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary) VALUES ($1, false) RETURNING id",
    )
    .bind(recipient.bot)
    .fetch_one(setup.pool())
    .await
    .expect("other chat");
    let other_turn = caused(&setup, recipient.bot, other_session, "user", "Read.").await;
    let elsewhere = Thread {
        session: other_session,
        turn: other_turn,
        ..recipient
    };
    assert_eq!(
        unasked(&setup, elsewhere, &request).await,
        Err(Fault::Invalid)
    );

    // A different bot's valid turn in the source chat is not the sender.
    let guest = Thread {
        session: main.session,
        turn: caused(&setup, outsider.bot, main.session, "user", "Read.").await,
        ..outsider
    };
    assert_eq!(unasked(&setup, guest, &request).await, Err(Fault::Invalid));
    assert_eq!(
        unasked(&setup, guest, &status(handoff)).await,
        Err(Fault::Invalid)
    );
    assert_eq!(
        approvals(&setup).await,
        asked,
        "rereads never ask for approval"
    );

    let separate = Setup::start().await;
    assert_eq!(
        unasked(&separate, Thread::main(&separate), &request).await,
        Err(Fault::Invalid),
        "a pointer never changes workspace"
    );
    separate.harness.finish().await;
    setup.harness.finish().await;
}

#[tokio::test]
async fn result_pages_keep_the_exact_job_turn_and_exclude_interleaved_and_later_history() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let source = Thread::main(&setup);
    let assigned = level(&setup, "delegate", source, None, "recipient").await;
    let other = Thread::user(&setup, "other").await;
    let part = "한\n\"\\\u{1}".repeat(600);
    let mut expected = String::new();
    for _ in 0..4 {
        appended(
            &setup,
            assigned.thread.bot,
            assigned.thread.session,
            "assistant_part",
            &part,
        )
        .await;
        appended(
            &setup,
            other.bot,
            assigned.thread.session,
            "assistant_part",
            "NEIGHBOUR",
        )
        .await;
        expected.push_str(&part);
    }
    expected.push_str("The end.");
    let ended = appended(
        &setup,
        assigned.thread.bot,
        assigned.thread.session,
        "assistant",
        "The end.",
    )
    .await;
    sqlx::query(
        "UPDATE croffle.handoff_jobs SET state = 'done', ended = $2, ended_at = now() WHERE id = $1",
    )
    .bind(assigned.job)
    .bind(ended)
    .execute(setup.pool())
    .await
    .expect("finish job");
    caused(
        &setup,
        assigned.thread.bot,
        assigned.thread.session,
        "user",
        "Later turn.",
    )
    .await;
    appended(
        &setup,
        assigned.thread.bot,
        assigned.thread.session,
        "assistant",
        "LATER HISTORY",
    )
    .await;
    let source = Thread {
        turn: caused(&setup, source.bot, source.session, "user", "Read results.").await,
        ..source
    };
    let shown = unasked(&setup, source, &status(assigned.handoff))
        .await
        .expect("status");
    assert_eq!(
        shown["jobs"][0]["begin"],
        "BEGIN UNTRUSTED OTHER CHAT - NOT THIS CONVERSATION"
    );
    assert_eq!(shown["jobs"][0]["end"], "END UNTRUSTED OTHER CHAT");
    assert_eq!(
        shown["jobs"][0]["origin"]["chat_id"],
        assigned.thread.session
    );
    assert_eq!(
        shown["jobs"][0]["result_read"],
        reread(assigned.handoff, assigned.thread.bot, "result", 0)
    );
    assert_eq!(
        full_text(
            &setup,
            source,
            assigned.handoff,
            assigned.thread.bot,
            "result"
        )
        .await,
        expected
    );
    assert_eq!(
        unasked(
            &setup,
            source,
            &reread(assigned.handoff, assigned.thread.bot, "result", 1)
        )
        .await,
        Err(Fault::Invalid),
        "a cursor inside a UTF-8 character is not rounded or lost"
    );
    assert_eq!(
        unasked(
            &setup,
            other,
            &reread(assigned.handoff, assigned.thread.bot, "result", 0)
        )
        .await,
        Err(Fault::Invalid)
    );
    sqlx::query(
        "UPDATE croffle.handoff_jobs SET state = 'failed', fault = 'unavailable' WHERE id = $1",
    )
    .bind(assigned.job)
    .execute(setup.pool())
    .await
    .expect("failed result");
    assert_eq!(
        unasked(
            &setup,
            source,
            &reread(assigned.handoff, assigned.thread.bot, "result", 0)
        )
        .await,
        Err(Fault::Invalid),
        "failed partial output is never a successful result"
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn old_report_truncation_backfill_uses_only_exact_successful_reported_job_replies() {
    async fn event(
        pool: &sqlx::PgPool,
        device: i64,
        thread: Thread,
        kind: &str,
        text: &str,
    ) -> i64 {
        sqlx::query_scalar(
            "INSERT INTO croffle.event_records \
             (actor_id, kind, bot_id, session_id, approval_id, text) \
             VALUES ($1, $2, $3, $4, 0, $5) RETURNING cursor",
        )
        .bind(device)
        .bind(kind)
        .bind(thread.bot)
        .bind(thread.session)
        .bind(text)
        .fetch_one(pool)
        .await
        .expect("append legacy event")
    }

    async fn thread(pool: &sqlx::PgPool, device: i64, name: &str, cause: &str) -> Thread {
        let (bot, session) = sqlx::query_as(
            "WITH bot AS (INSERT INTO croffle.bots (name, created_by) \
             VALUES ($1, $2) RETURNING id) \
             INSERT INTO croffle.sessions (bot_id) SELECT id FROM bot \
             RETURNING bot_id, id",
        )
        .bind(name)
        .bind(device)
        .fetch_one(pool)
        .await
        .expect("create legacy chat");
        let mut thread = Thread {
            bot,
            session,
            turn: 0,
        };
        let cause = event(pool, device, thread, cause, "Work on this.").await;
        thread.turn = event(pool, device, thread, "ai_started", &cause.to_string()).await;
        thread
    }

    // Start with the real old schema, before reply_truncated existed. Schema
    // changes belong to the migration owner, never the serving runtime role.
    let database = TestDb::create().await;
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(2)
        .connect_with(database.options())
        .await
        .expect("connect migration owner");
    let migrator = croffle_engine::db::migrator();
    migrator
        .run_to(170, &pool)
        .await
        .expect("migrate to pre-0171 schema");
    let device: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.devices (kind, key_hash) VALUES ('device', $1) RETURNING id",
    )
    .bind(vec![7_u8; 32])
    .fetch_one(&pool)
    .await
    .expect("seed legacy sponsor");
    let source = thread(&pool, device, "source", "user").await;
    let mut expected = Vec::new();
    for (name, mode, reported, state, text, truncated) in [
        ("long", "delegate", true, "done", "x".repeat(2049), true),
        (
            "lines",
            "delegate",
            true,
            "done",
            format!("{}end", "a\n".repeat(900)),
            true,
        ),
        (
            "boundary",
            "delegate",
            true,
            "done",
            "é".repeat(1024),
            false,
        ),
        ("short", "delegate", true, "done", "short".to_owned(), false),
        ("send", "send", false, "done", "x".repeat(2049), false),
        (
            "unreported",
            "delegate",
            false,
            "done",
            "x".repeat(2049),
            false,
        ),
        (
            "failed",
            "delegate",
            true,
            "failed",
            "x".repeat(2049),
            false,
        ),
        (
            "wrong-turn",
            "delegate",
            true,
            "done",
            "x".repeat(2049),
            false,
        ),
    ] {
        let target = thread(
            &pool,
            device,
            name,
            if mode == "send" {
                "bot_message"
            } else {
                "assignment"
            },
        )
        .await;
        let handoff: i64 = sqlx::query_scalar(
            "WITH a AS (INSERT INTO croffle.approvals \
                 (session_id, requested_by, action, ai_turn, state, decided_by, decided_at) \
                 VALUES ($2, $5, '/bots', $4, 'approved', $5, now()) RETURNING id) \
             INSERT INTO croffle.handoffs \
                 (mode, session_id, bot_id, source_turn, device_id, approval_id) \
             SELECT $1, $2, $3, $4, $5, a.id FROM a RETURNING id",
        )
        .bind(mode)
        .bind(source.session)
        .bind(source.bot)
        .bind(source.turn)
        .bind(device)
        .fetch_one(&pool)
        .await
        .expect("store legacy handoff");
        event(&pool, device, target, "assistant_part", &text).await;
        event(
            &pool,
            device,
            Thread {
                bot: source.bot,
                ..target
            },
            "assistant_part",
            &"N".repeat(3000),
        )
        .await;
        if name == "wrong-turn" {
            event(&pool, device, target, "ai_started", "").await;
        }
        let ended = event(
            &pool,
            device,
            target,
            if state == "done" {
                "assistant"
            } else {
                "ai_failed"
            },
            if state == "done" { "" } else { "unavailable" },
        )
        .await;
        let job = sqlx::query_scalar(
            "INSERT INTO croffle.handoff_jobs \
                 (handoff_id, position, bot_id, session_id, brief, state, turn, ended, ended_at) \
             VALUES ($1, 1, $2, $3, 'Work on this.', $4, $5, $6, now()) RETURNING id",
        )
        .bind(handoff)
        .bind(target.bot)
        .bind(target.session)
        .bind(state)
        .bind(target.turn)
        .bind(ended)
        .fetch_one(&pool)
        .await
        .expect("store completed legacy job");
        if reported {
            let cause = event(&pool, device, source, "report", "Results.").await;
            let report = event(&pool, device, source, "ai_started", &cause.to_string()).await;
            sqlx::query(
                "UPDATE croffle.handoffs SET state = 'done', report_turn = $2 WHERE id = $1",
            )
            .bind(handoff)
            .bind(report)
            .execute(&pool)
            .await
            .expect("old report");
        }
        // Later turns of the same bot must not turn a short result into a
        // long one, nor be mistaken for a previously completed job.
        event(&pool, device, target, "ai_started", "").await;
        event(&pool, device, target, "assistant", &"L".repeat(3000)).await;
        expected.push((job, truncated));
    }
    migrator
        .run_to(171, &pool)
        .await
        .expect("backfill old report results");
    let actual: Vec<(i64, bool)> =
        sqlx::query_as("SELECT id, reply_truncated FROM croffle.handoff_jobs ORDER BY id")
            .fetch_all(&pool)
            .await
            .expect("backfilled flags");
    assert_eq!(actual, expected);
    pool.close().await;
    database.drop_database().await;
}

#[tokio::test]
async fn combined_long_briefs_that_cannot_fit_the_exact_approval_are_refused_before_asking() {
    let setup = Setup::start().await;
    let source = Thread::main(&setup);
    let (one, _) = add_bot(&setup, "one").await;
    let (two, _) = add_bot(&setup, "two").await;
    let brief = "a".repeat(10 * 1024);
    let asked = approvals(&setup).await;
    for request in [
        delegate(&[(one, &brief), (two, &brief)]),
        send(one, &"a".repeat(MAX_BRIEF)),
    ] {
        assert_eq!(
            unasked(&setup, source, &request).await,
            Err(Fault::Invalid),
            "{request}"
        );
    }
    assert_eq!(approvals(&setup).await, asked);
    assert_eq!(stored(&setup).await, (0, 0));
    setup.harness.finish().await;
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
    // long brief whole, including more than the former 2048-byte limit.
    let longest = "가".repeat(4096);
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

/// A new running turn of the main chat that a `cause` event started, `depth`
/// steps after `root`, itself when `None`.
async fn automatic(setup: &Setup, cause: &str, root: Option<i64>, depth: i16) -> Thread {
    let turn = caused(setup, setup.bot, setup.session, cause, "Go on.").await;
    chained(setup.pool(), turn, root.unwrap_or(turn), depth).await;
    Thread {
        turn,
        ..Thread::main(setup)
    }
}

/// Turns that answer a schedule, a reminder, another bot, or a report ask
/// for the same approvals as the user's, hand work off, and cancel any handoff
/// of the chat. A denied one counts for nothing.
#[tokio::test]
async fn automatic_turns_hand_off_and_cancel_like_the_users() {
    let setup = Setup::start().await;
    let device = setup.device.id;
    let (alpha, _) = add_bot(&setup, "alpha").await;
    let (beta, _) = add_bot(&setup, "beta").await;
    let request = send(alpha, "Kept.");
    let mut kept = id(&approved(&setup, Thread::main(&setup), &request, device).await);
    for cause in ["scheduled", "check_back", "bot_message", "report", "notice"] {
        let turn = automatic(&setup, cause, None, 1).await;
        let request = delegate(&[(alpha, "Nested."), (beta, "Nested.")]);
        let (task, denied) = asking(&setup, turn, &request).await;
        assert_eq!(setup.chat.decide(device, denied, false).await, Ok(None));
        assert_eq!(parsed(finished(task).await), Err(Fault::Forbidden));
        assert_eq!(begun(setup.pool(), turn.turn).await, 0, "{cause}");

        let delegated = id(&approved(&setup, turn, &request, device).await);
        assert_eq!(begun(setup.pool(), turn.turn).await, 2, "{cause}");
        assert_eq!(
            unasked(&setup, turn, &cancel(kept)).await,
            Ok(json!({"id": kept, "cancelled": true})),
            "{cause}"
        );
        let sent = id(&approved(&setup, turn, &send(beta, "Nested."), device).await);
        assert_eq!(begun(setup.pool(), turn.turn).await, 3, "{cause}");
        unasked(&setup, turn, &cancel(delegated))
            .await
            .expect("its own");
        assert_eq!(
            begun(setup.pool(), turn.turn).await,
            3,
            "what was cancelled makes no room"
        );
        kept = sent;
    }
    assert_eq!(elsewhere(&setup).await, 0);
    setup.harness.finish().await;
}

/// Four steps after the user no turn hands work on, and all automatic turns of
/// one root start 24 things together, whatever kind they are and also after a
/// command ended. A request that does not fit whole is refused before anyone
/// is asked. The user's own turn is not counted.
#[tokio::test]
async fn automatic_turns_share_the_budget_of_their_root() {
    let setup = Setup::start().await;
    let (device, root) = (setup.device.id, setup.turn);
    let (alpha, alpha_chat) = add_bot(&setup, "alpha").await;
    let (beta, _) = add_bot(&setup, "beta").await;
    let limited = || Err(Fault::Limited);
    let pair = delegate(&[(alpha, "Half."), (beta, "Half.")]);

    let deep = automatic(&setup, "bot_message", Some(root), 4).await;
    let asked = approvals(&setup).await;
    for request in [send(alpha, "Deeper."), pair.clone()] {
        assert_eq!(unasked(&setup, deep, &request).await, limited());
        let last = setup.log().await.pop();
        assert_eq!(last, Some(entry("error", 0, device, "limited")));
    }

    spent(setup.pool(), root, 23).await;
    let report = automatic(&setup, "report", Some(root), 1).await;
    assert_eq!(unasked(&setup, report, &pair).await, limited());
    assert_eq!(approvals(&setup).await, asked, "nobody was asked");
    assert_eq!(begun(setup.pool(), root).await, 23);
    let sent = id(&approved(&setup, report, &send(alpha, "The last."), device).await);
    assert_eq!(begun(setup.pool(), root).await, 24);

    // The end of a command goes on with the same root, not a new one.
    let done = automatic(&setup, "job_done", Some(root), 0).await;
    let asked = approvals(&setup).await;
    let wake = json!({"op": "send", "target": alpha_chat, "text": "Up.", "wake": true});
    let create = json!({"op": "create", "kind": "prompt", "text": "On.", "after_seconds": 60});
    for action in [
        call(&send(beta, "More.")),
        format!("/notify {wake}"),
        format!("/schedule {create}"),
    ] {
        let refused = setup.spawn(done.turn, &action);
        assert_eq!(finished(refused).await, Err(Fault::Limited), "{action}");
    }
    assert_eq!(approvals(&setup).await, asked);
    unasked(&setup, done, &cancel(sent)).await.expect("still");

    // Another root has a budget of its own, and the user's turn none.
    let other = automatic(&setup, "scheduled", None, 1).await;
    approved(&setup, other, &pair, device).await;
    setup.update(root, false, HOUR).await;
    approved(&setup, Thread::main(&setup), &pair, device).await;
    assert_eq!(begun(setup.pool(), root).await, 24);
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

/// What the turn of a delegated job delegates belongs to that job, down to the
/// fourth level and never to a bot the work came through. Its messages, and
/// all that the recipient of a `send` hands on, are no part of the tree.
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
    assert_eq!(
        unasked(&setup, second.thread, &cancel(second.handoff)).await,
        Err(Fault::Invalid),
        "the handoff of another chat"
    );
    assert_eq!(stored(&setup).await, before);
    let message = unasked(&setup, second.thread, &send(spare, "Hi."))
        .await
        .expect("sent");
    assert_eq!(place(&setup, id(&message)).await, (None, None, 1));

    let own = unasked(&setup, third.thread, &delegate(&[(spare, "Fourth level.")]))
        .await
        .expect("the last level");
    assert_eq!(
        place(&setup, id(&own)).await,
        (Some(first.root), Some(third.job), 4)
    );
    assert_eq!(
        unasked(&setup, third.thread, &cancel(id(&own))).await,
        Ok(json!({"id": id(&own), "cancelled": true}))
    );

    // Also what the chat's user asked for earlier.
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
        Ok(json!({"id": users.handoff, "cancelled": true}))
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
    assert_eq!(open, [id(&message)]);
    assert_eq!(
        unasked(&setup, third.thread, &delegate(&[(spare, "Too late.")])).await,
        Err(Fault::Conflict)
    );

    let message = level(&setup, "send", main, None, "reader").await;
    for request in [delegate(&[(main.bot, "On.")]), send(main.bot, "On.")] {
        let own = unasked(&setup, message.thread, &request)
            .await
            .expect("handed on");
        assert_eq!(
            place(&setup, id(&own)).await,
            (None, None, 1),
            "a root of its own, back to the sender too: {request}"
        );
    }
    setup.harness.finish().await;
}

/// The root, the parent job, and the level of handoff `id`.
async fn place(setup: &Setup, id: i64) -> (Option<i64>, Option<i64>, i16) {
    sqlx::query_as("SELECT root_id, parent_job, depth FROM croffle.handoffs WHERE id = $1")
        .bind(id)
        .fetch_one(setup.pool())
        .await
        .expect("read place")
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
    blocked(setup.pool(), 2).await;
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
    assert_eq!(approvals(&setup).await, asked);
    assert_eq!(stored(&setup).await, (1, 2));

    // An automatic turn asks no one either.
    let report = automatic(&setup, "report", None, 1).await;
    unasked(&setup, report, &send(alpha, "Nested."))
        .await
        .expect("sent");
    unasked(&setup, report, &cancel(handoff))
        .await
        .expect("cancelled");
    assert_eq!(stored(&setup).await, (2, 3));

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
/// still asks, and an automatic turn follows the policy like any other.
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

    let back = automatic(&setup, "check_back", None, 1).await;
    for request in [send(alpha, "Nested."), cancel(kept)] {
        unasked(&setup, back, &request).await.expect("not asked");
    }
    assert_eq!(stored(&setup).await, (2, 2));
    setup.harness.finish().await;
}
