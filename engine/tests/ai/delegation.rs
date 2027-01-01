//! Bot work that a restart cut, and work that a delegated job hands on, end
//! to end like the handoff tests around it, in automatic approval mode
//! unless a test says otherwise. A cut turn is a turn whose engine is dropped
//! while its CLI runs, followed by the startup recovery of the next engine.
//! The bots work in a line: the user's bot delegates to Scout, Scout to
//! Scribe, and Scribe to Ranger, so each pass runs one turn and the plan of
//! its account decides what it does. Nested in `handoffs.rs` for its helpers.

use croffle_engine::auth::Auth;
use croffle_engine::channels::Channels;
use croffle_engine::chat::{self, schedule};
use croffle_engine::config::ApprovalMode;
use croffle_proto::v1;
use serde_json::{Value, json};

use super::super::{Env, POLL, WAIT, joined, wait_runs};
use super::{
    SCOUT_BRIEF, SCRIBE_BRIEF, SOURCE, add_bot, answers_of, approved, bots, choose, crew,
    events_in, framed, handoff, job, ok_json, prompt_of, quoted, recipients, turns, wait_in,
};
use crate::fakes::{TOKEN_A, TOKEN_B, escaped, tag};
use crate::support::request_with_body;

pub(super) const RANGER_BRIEF: &str = "Count the runbooks that name no owner.";
pub(super) const RESUMED: &str = "Resumed after a restart.\n\n";
/// Reply of a fake that ran its tool calls, and of one on `bravo` that
/// just answers.
const HANDED_ON: &str = "tools done";
pub(super) const BRAVO_REPLY: &str = "Hello from bravo\n\nBye.";

/// The bots of a line with their chats; Scout and Ranger answer on the
/// `bravo` account, Scribe and the user's bot on `alpha`.
pub(super) struct Line {
    pub(super) scout: (i64, i64),
    pub(super) scribe: (i64, i64),
    pub(super) ranger: (i64, i64),
}

pub(super) async fn line(env: &Env) -> Line {
    let (scout, scribe) = crew(env).await;
    let ranger = add_bot(env, "Ranger").await;
    let bravo: i64 = sqlx::query_scalar("SELECT id FROM croffle.ai_accounts WHERE label = 'Bravo'")
        .fetch_one(&env.pool)
        .await
        .expect("read the bravo account");
    choose(env, ranger.0, bravo).await;
    Line {
        scout,
        scribe,
        ranger,
    }
}

pub(super) fn delegate(target: i64, brief: &str) -> String {
    bots(&json!({"op": "delegate", "jobs": [{"target": target, "text": brief}]}))
}

/// Runs the user's request in the first bot's chat, where it calls
/// `actions`; answers its tool answers.
pub(super) async fn asked(env: &Env, actions: &[String]) -> Vec<(bool, String)> {
    env.fakes.plan("codex", TOKEN_A, "tools");
    env.fakes.actions(actions);
    assert_eq!(joined(env.send("Take care of it.")).await, Ok(()));
    env.answers()
}

/// The handoff that a successful `delegate` answer names.
pub(super) fn receipt(answer: &(bool, String)) -> i64 {
    ok_json(answer)["id"].as_i64().expect("handoff ID")
}

/// One pass of an engine that just started; answers how many turns ran.
pub(super) async fn pass(env: &Env) -> usize {
    schedule::pass(&env.engine(), &Channels::default())
        .await
        .expect("schedule pass")
}

/// One pass whose only turn, on the account of `token`, calls `actions`.
pub(super) async fn works(env: &Env, token: &str, actions: &[String]) -> Vec<(bool, String)> {
    env.fakes.plan("codex", token, "tools");
    env.fakes.actions(actions);
    assert_eq!(pass(env).await, 1);
    answers_of(env, tag(token))
}

/// One pass whose only turn, on the account of `token`, just replies.
pub(super) async fn replies(env: &Env, token: &str) {
    env.fakes.plan("codex", token, "reply");
    assert_eq!(pass(env).await, 1);
}

/// Starts the turn that is ready in `session`, on the account of `token`,
/// and drops its engine once `handed_on` handoffs are stored; answers its
/// `ai_started`.
async fn dropped(env: &Env, session: i64, token: &str, handed_on: i64) -> v1::Event {
    let mark = env.latest().await;
    let runs = env.fakes.tuning("codex").len();
    let running = {
        let chat = env.engine();
        tokio::spawn(async move { schedule::pass(&chat, &Channels::default()).await })
    };
    let started = wait_in(env, session, mark, "ai_started").await;
    wait_runs(env, runs + 1).await;
    stored(env, handed_on).await;
    running.abort();
    assert!(running.await.is_err_and(|error| error.is_cancelled()));
    env.fakes.assert_stopped("codex", tag(token)).await;
    assert_eq!(turns(env, &[session]).await, [Some(started.cursor)]);
    started
}

/// Waits until `count` handoffs are stored.
async fn stored(env: &Env, count: i64) {
    let deadline = tokio::time::Instant::now() + WAIT;
    while env.count("croffle.handoffs").await < count {
        assert!(tokio::time::Instant::now() < deadline, "handed on in time");
        tokio::time::sleep(POLL).await;
    }
}

/// Starts the turn that is ready in `session` and cuts it by a restart.
async fn cut(env: &Env, session: i64, token: &str) -> v1::Event {
    env.fakes.plan("codex", token, "gate");
    let started = dropped(env, session, token, 0).await;
    chat::recover(&env.pool).await.expect("recover");
    let last = events_in(env, session, started.cursor).await;
    let last = last.last().expect("an ending");
    assert_eq!(
        (last.kind.as_str(), last.text.as_str()),
        ("ai_failed", chat::INTERRUPTED)
    );
    started
}

/// Texts of the events of `kind` in `session`, oldest first.
pub(super) async fn texts(env: &Env, session: i64, kind: &str) -> Vec<String> {
    events_in(env, session, 0)
        .await
        .into_iter()
        .filter(|event| event.kind == kind)
        .map(|event| event.text)
        .collect()
}

/// State of the job of handoff `id` for `bot`.
pub(super) async fn state(env: &Env, id: i64, bot: i64) -> String {
    job(env, id, bot).await.0
}

/// Lets another engine hold the reply lease of `session`, or frees it.
async fn hold(env: &Env, session: i64, held: bool) {
    sqlx::query(
        "UPDATE croffle.sessions SET lease = CASE WHEN $2 THEN -1 END, \
             lease_expires = CASE WHEN $2 THEN now() + interval '1 hour' END WHERE id = $1",
    )
    .bind(session)
    .bind(held)
    .execute(&env.pool)
    .await
    .expect("change the lease");
}

/// A job cut by a restart runs once more, after an event and a prompt that
/// say so, and completes; its first attempt stays in the chat. The report,
/// cut as well, is also given once more, and then nothing runs again.
#[tokio::test(flavor = "multi_thread")]
async fn a_cut_job_and_a_cut_report_run_once_more() {
    let env = Env::start_in(ApprovalMode::Auto).await;
    let ((scout, scout_session), _) = crew(&env).await;
    let id = receipt(&asked(&env, &[delegate(scout, SCOUT_BRIEF)]).await[0]);

    let first = cut(&env, scout_session, TOKEN_B).await;
    let reread = bots(&json!({"op":"read","id":id,"target":scout,"kind":"brief"}));
    let answers = works(&env, TOKEN_B, &[reread]).await;
    assert_eq!(ok_json(&answers[0])["text"], SCOUT_BRIEF);
    let assignments = texts(&env, scout_session, "assignment").await;
    let brief = format!(
        "Assigned by bot {SOURCE} (#{}); the result goes back to its chat.\n\n{SCOUT_BRIEF}",
        env.bot
    );
    assert_eq!(assignments, [brief.clone(), format!("{RESUMED}{brief}")]);
    let prompt = prompt_of(&env, "bravo");
    framed(&prompt, &assignments[1]);
    for phrase in ["may already have taken effect", "before you repeat"] {
        assert!(prompt.contains(phrase), "{phrase:?} in {prompt:?}");
    }
    assert_eq!(texts(&env, scout_session, "assistant").await.len(), 1);
    let (_, turn, _, _) = job(&env, id, scout).await;
    assert!(turn > Some(first.cursor), "linked to its second turn");

    let reported = cut(&env, env.session, TOKEN_A).await;
    let (open, .., report) = handoff(&env, id).await;
    assert_eq!((open.as_str(), report), ("open", None));
    let rereads = [
        bots(&json!({"op":"read","id":id,"target":scout,"kind":"brief"})),
        bots(&json!({"op":"read","id":id,"target":scout,"kind":"result"})),
    ];
    let answers = works(&env, TOKEN_A, &rereads).await;
    assert_eq!(ok_json(&answers[0])["text"], SCOUT_BRIEF);
    assert_eq!(ok_json(&answers[1])["text"], HANDED_ON);
    let reports = texts(&env, env.session, "report").await;
    assert_eq!(reports.len(), 2);
    assert_eq!(reports[1], format!("{RESUMED}{}", reports[0]));
    assert!(
        reports[0].ends_with(quoted(HANDED_ON).trim_end()),
        "{}",
        reports[0]
    );
    let prompt = prompt_of(&env, "alpha");
    framed(&prompt, &reports[1]);
    assert!(prompt.contains("may already have taken effect"), "{prompt}");
    let (done, .., report) = handoff(&env, id).await;
    assert_eq!(done, "done");
    assert!(report > Some(reported.cursor));

    chat::recover(&env.pool).await.expect("recover");
    assert_eq!(pass(&env).await, 0);
    env.finish().await;
}

/// A second cut ends a job as failed, which is reported, and leaves a report
/// as it is.
#[tokio::test(flavor = "multi_thread")]
async fn work_cut_twice_is_not_resumed_again() {
    let env = Env::start_in(ApprovalMode::Auto).await;
    let ((scout, scout_session), _) = crew(&env).await;
    let id = receipt(&asked(&env, &[delegate(scout, SCOUT_BRIEF)]).await[0]);
    cut(&env, scout_session, TOKEN_B).await;
    let second = cut(&env, scout_session, TOKEN_B).await;

    cut(&env, env.session, TOKEN_A).await;
    let (failed, turn, _, fault) = job(&env, id, scout).await;
    assert_eq!(
        (failed.as_str(), turn, fault.as_deref()),
        ("failed", Some(second.cursor), Some(chat::INTERRUPTED))
    );
    cut(&env, env.session, TOKEN_A).await;
    let reports = texts(&env, env.session, "report").await;
    assert_eq!(reports.len(), 2);
    assert!(
        reports[0].ends_with(&format!("1. Scout (#{scout}): failed (interrupted)")),
        "{}",
        reports[0]
    );
    assert_eq!(pass(&env).await, 0);
    assert_eq!(handoff(&env, id).await.0, "done");
    assert_eq!(texts(&env, scout_session, "assignment").await.len(), 2);
    env.finish().await;
}

/// Work that may have sent something outside before the restart is not
/// started over, or it could send it twice; one that only read there is.
#[tokio::test(flavor = "multi_thread")]
async fn work_that_may_have_sent_something_is_not_repeated() {
    let env = Env::start_in(ApprovalMode::Auto).await;
    let ((scout, scout_session), _) = crew(&env).await;
    for (text, sent) in [
        ("/say slack hi", true),
        ("/slack send", true),
        ("/discord edit", true),
        ("/webhook send", true),
        (r#"/mcp call {"service":"Gmail","tool":"SEND"}"#, true),
        ("/slack history", false),
        ("/mcp list", false),
        ("/shell command", true),
    ] {
        let id = receipt(&asked(&env, &[delegate(scout, SCOUT_BRIEF)]).await[0]);
        env.fakes.plan("codex", TOKEN_B, "gate");
        dropped(&env, scout_session, TOKEN_B, 0).await;
        logged(&env, scout, scout_session, text).await;
        chat::recover(&env.pool).await.expect("recover");
        if !sent {
            replies(&env, TOKEN_B).await;
            replies(&env, TOKEN_A).await;
        } else {
            // The target gets a read-only unknown notice, not its job again.
            env.fakes.plan("codex", TOKEN_B, "reply");
            env.fakes.plan("codex", TOKEN_A, "reply");
            pass(&env).await;
            assert!(prompt_of(&env, "bravo").contains("interrupted-unknown"));
        }
        let (state, _, _, fault) = job(&env, id, scout).await;
        let expected = if sent {
            ("failed", Some(chat::INTERRUPTED))
        } else {
            ("done", None)
        };
        assert_eq!((state.as_str(), fault.as_deref()), expected, "{text}");
        assert_eq!(handoff(&env, id).await.0, "done", "{text}");
    }

    // A report that sent something is not given again either.
    let id = receipt(&asked(&env, &[delegate(scout, SCOUT_BRIEF)]).await[0]);
    replies(&env, TOKEN_B).await;
    env.fakes.plan("codex", TOKEN_A, "gate");
    dropped(&env, env.session, TOKEN_A, 0).await;
    logged(&env, env.bot, env.session, "/slack send").await;
    chat::recover(&env.pool).await.expect("recover");
    env.fakes.plan("codex", TOKEN_A, "reply");
    pass(&env).await;
    assert!(prompt_of(&env, "alpha").contains("interrupted-unknown"));
    assert_eq!(handoff(&env, id).await.0, "done");
    env.finish().await;
}

/// A turn that gave another bot work or woke another chat before a restart is
/// not started over either, or both would get it twice. A report that
/// delegated leaves the rest to the report on that.
#[tokio::test(flavor = "multi_thread")]
async fn a_turn_that_started_others_is_not_repeated() {
    let env = Env::start_in(ApprovalMode::Auto).await;
    let ((scout, scout_session), (scribe, scribe_session)) = crew(&env).await;
    let gives = async |session: i64, token: &str, action: &str| {
        env.fakes.plan("codex", token, "loop");
        env.fakes.action(&escaped(action));
        env.fakes.hold_loop();
        let mark = env.latest().await;
        let turn = tokio::spawn({
            let chat = env.engine();
            async move { schedule::pass(&chat, &Channels::default()).await }
        });
        wait_in(&env, session, mark, "result").await;
        turn.abort();
        assert!(turn.await.is_err_and(|error| error.is_cancelled()));
        env.fakes.assert_stopped("codex", tag(token)).await;
        env.fakes.release_loop();
        env.fakes.plan("codex", token, "reply");
        chat::recover(&env.pool).await.expect("recover");
        answers_of(&env, tag(token));
    };

    let note = bots(&json!({"op": "send", "target": scribe, "text": "Hold the rollout."}));
    let id = receipt(&asked(&env, &[delegate(scout, SCOUT_BRIEF)]).await[0]);
    gives(scout_session, TOKEN_B, &note).await;
    env.fakes.plan("codex", TOKEN_A, "reply");
    // Scribe's message, the report and an independent read-only unknown
    // notice may share this pass; delivery count is not the work contract.
    env.fakes.plan("codex", TOKEN_B, "reply");
    pass(&env).await;
    let (failed, _, _, fault) = job(&env, id, scout).await;
    assert_eq!(
        (failed.as_str(), fault.as_deref()),
        ("failed", Some(chat::INTERRUPTED))
    );
    assert_eq!(texts(&env, scout_session, "assignment").await.len(), 1);
    assert_eq!(texts(&env, scribe_session, "bot_message").await.len(), 1);

    let id = receipt(&asked(&env, &[delegate(scout, SCOUT_BRIEF)]).await[0]);
    replies(&env, TOKEN_B).await;
    gives(env.session, TOKEN_A, &delegate(scribe, SCRIBE_BRIEF)).await;
    assert_eq!(handoff(&env, id).await.0, "done");
    env.fakes.plan("codex", TOKEN_A, "reply");
    pass(&env).await;
    assert_eq!(texts(&env, scribe_session, "assignment").await.len(), 1);
    replies(&env, TOKEN_A).await;
    let reports = texts(&env, env.session, "report").await;
    assert_eq!(reports.len(), 3);
    assert!(reports[2].contains("Scribe"), "{}", reports[2]);
    assert!(reports.iter().all(|text| !text.starts_with(RESUMED)));
    assert_eq!(pass(&env).await, 0);
    env.finish().await;
}

/// Logs a tool call `text` of the turn that `bot` has open in `session`.
async fn logged(env: &Env, bot: i64, session: i64, text: &str) {
    sqlx::query(
        "INSERT INTO croffle.events (actor_id, kind, bot_id, session_id, approval_id, text) \
         VALUES ($1, 'ai_tool', $2, $3, 0, $4)",
    )
    .bind(env.device)
    .bind(bot)
    .bind(session)
    .bind(text)
    .execute(&env.pool)
    .await
    .expect("log a call");
}

/// Only a restart repeats work: neither a failure of the job or report
/// itself does, nor a restart that came after the user's Stop. A one-way
/// message is resumed like a job.
#[tokio::test(flavor = "multi_thread")]
async fn failed_and_stopped_work_is_not_repeated() {
    let env = Env::start_in(ApprovalMode::Auto).await;
    let ((scout, scout_session), _) = crew(&env).await;
    asked(&env, &[delegate(scout, SCOUT_BRIEF)]).await;
    env.fakes.plan("codex", TOKEN_B, "broken");
    assert_eq!(pass(&env).await, 1);
    env.fakes.plan("codex", TOKEN_A, "broken");
    assert_eq!(pass(&env).await, 1, "the report");
    chat::recover(&env.pool).await.expect("recover");
    assert_eq!(pass(&env).await, 0);

    let id = receipt(&asked(&env, &[delegate(scout, SCOUT_BRIEF)]).await[0]);
    env.fakes.plan("codex", TOKEN_B, "gate");
    let started = dropped(&env, scout_session, TOKEN_B, 0).await;
    let stop = env.chat.cancel(env.device, scout_session, started.cursor);
    assert_eq!(stop.await, Ok(()));
    chat::recover(&env.pool).await.expect("recover");
    replies(&env, TOKEN_A).await;
    let (failed, turn, _, fault) = job(&env, id, scout).await;
    assert_eq!(
        (failed.as_str(), turn, fault.as_deref()),
        ("failed", Some(started.cursor), Some(chat::INTERRUPTED))
    );
    assert_eq!(texts(&env, scout_session, "assignment").await.len(), 2);
    assert_eq!(texts(&env, env.session, "report").await.len(), 2);

    let note = bots(&json!({"op": "send", "target": scout, "text": "Hold the rollout."}));
    let id = receipt(&asked(&env, &[note]).await[0]);
    cut(&env, scout_session, TOKEN_B).await;
    replies(&env, TOKEN_B).await;
    let messages = texts(&env, scout_session, "bot_message").await;
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[1], format!("{RESUMED}{}", messages[0]));
    assert_eq!(pass(&env).await, 0);
    assert_eq!(handoff(&env, id).await.0, "done");
    env.finish().await;
}

/// Work delegated through three levels comes back level by level, with one
/// report in each chat that delegated. Each job waits meanwhile without a
/// turn or lease, its result is the reply to the report, and that report turn
/// is no news to the user.
#[tokio::test(flavor = "multi_thread")]
async fn nested_work_reports_up_level_by_level() {
    let env = Env::start_in(ApprovalMode::Auto).await;
    let Line {
        scout,
        scribe,
        ranger,
    } = line(&env).await;
    let root = receipt(&asked(&env, &[delegate(scout.0, SCOUT_BRIEF)]).await[0]);
    let second = receipt(&works(&env, TOKEN_B, &[delegate(scribe.0, SCRIBE_BRIEF)]).await[0]);
    let prompt = prompt_of(&env, "bravo");
    assert!(prompt.contains("You may delegate parts of it"), "{prompt}");
    let third = receipt(&works(&env, TOKEN_A, &[delegate(ranger.0, RANGER_BRIEF)]).await[0]);
    replies(&env, TOKEN_B).await;

    // Ranger is done; Scout and Scribe wait and hold nothing.
    let tree: Vec<(i64, i16, Option<i64>, i64, i64)> = sqlx::query_as(
        "SELECT id, depth, root_id, session_id, device_id FROM croffle.handoffs ORDER BY id",
    )
    .fetch_all(&env.pool)
    .await
    .expect("read handoffs");
    assert_eq!(
        tree,
        [
            (root, 1, None, env.session, env.device),
            (second, 2, Some(root), scout.1, env.device),
            (third, 3, Some(root), scribe.1, env.device),
        ]
    );
    let sessions = [env.session, scout.1, scribe.1, ranger.1];
    assert_eq!(turns(&env, &sessions).await, [None; 4]);
    let leases: i64 =
        sqlx::query_scalar("SELECT count(*) FROM croffle.sessions WHERE lease IS NOT NULL")
            .fetch_one(&env.pool)
            .await
            .expect("count leases");
    assert_eq!(leases, 0);
    let status = bots(&json!({"op": "status", "id": root}));
    let shown = ok_json(&asked(&env, &[status]).await[0]);
    let (_, turn, ..) = job(&env, root, scout.0).await;
    assert_eq!(
        shown["jobs"],
        json!([{"target": scout.0, "name": "Scout", "state": "waiting", "turn": turn,
                "result": null, "fault": null}])
    );
    assert_eq!(state(&env, second, scribe.0).await, "waiting");

    // Scribe's report turn finishes its job; what it reports on is over.
    let cancel = bots(&json!({"op": "cancel", "id": third}));
    let assignment = bots(&json!({"op":"read","id":second,"target":scribe.0,"kind":"brief"}));
    let sent = bots(&json!({"op":"read","id":third,"target":ranger.0,"kind":"brief"}));
    let result = bots(&json!({"op":"read","id":third,"target":ranger.0,"kind":"result"}));
    let answers = works(&env, TOKEN_A, &[cancel, assignment, sent, result]).await;
    assert_eq!(answers[0], (false, "conflict".to_owned()));
    assert_eq!(ok_json(&answers[1])["text"], SCRIBE_BRIEF);
    assert_eq!(ok_json(&answers[2])["text"], RANGER_BRIEF);
    assert_eq!(ok_json(&answers[3])["text"], BRAVO_REPLY);
    let prompt = prompt_of(&env, "alpha");
    let report = &texts(&env, scribe.1, "report").await[0];
    framed(&prompt, report);
    assert!(
        report.ends_with(quoted(BRAVO_REPLY).trim_end()),
        "Ranger's reply: {report}"
    );
    assert!(prompt.contains("goes back to the bot that assigned"));
    let header = format!("Your assignment from bot Scout (#{}):\n", scout.0);
    let assignment: Value = serde_json::from_str(
        prompt
            .split_once(&header)
            .expect("assignment header")
            .1
            .lines()
            .next()
            .expect("brief"),
    )
    .expect("marked assignment");
    assert_eq!(assignment["origin"]["chat_id"], scout.1);
    assert_eq!(assignment["text"], quoted(SCRIBE_BRIEF));

    // Scout gets Scribe's reply to its report, the user Scout's.
    replies(&env, TOKEN_B).await;
    let report = &texts(&env, scout.1, "report").await[0];
    assert!(report.ends_with(quoted(HANDED_ON).trim_end()), "{report}");
    replies(&env, TOKEN_A).await;
    let report = &texts(&env, env.session, "report").await[0];
    assert!(report.ends_with(quoted(BRAVO_REPLY).trim_end()), "{report}");
    assert_eq!(pass(&env).await, 0);
    for (session, assignments, reports) in [
        (env.session, 0, 1),
        (scout.1, 1, 1),
        (scribe.1, 1, 1),
        (ranger.1, 1, 0),
    ] {
        assert_eq!(
            texts(&env, session, "assignment").await.len(),
            assignments,
            "{session}"
        );
        assert_eq!(texts(&env, session, "report").await.len(), reports);
    }
    for (id, bot) in [(root, scout.0), (second, scribe.0), (third, ranger.0)] {
        assert_eq!(state(&env, id, bot).await, "done");
        assert_eq!(handoff(&env, id).await.0, "done");
    }

    let bearer = format!("Authorization: Bearer {}", env.key);
    let inbox = request_with_body(env.addr(), "GET", "/api/inbox", &[&bearer], "").await;
    assert_eq!(inbox.status, 200, "{inbox:?}");
    let inbox: Value = serde_json::from_str(&inbox.body).expect("JSON");
    let items = inbox["items"].as_array().expect("inbox items");
    assert!(!items.is_empty());
    for item in items {
        assert_eq!(item["session"], env.session.to_string(), "{item}");
    }
    env.finish().await;
}

/// What a job hands on under the manual policy waits for a device like any
/// request of its bot, says whose work it belongs to, and keeps the sponsor
/// of the job. Its target may hand it on too.
#[tokio::test(flavor = "multi_thread")]
async fn a_job_asks_for_its_own_delegation_and_keeps_the_sponsor() {
    let env = Env::start().await;
    let ((scout, scout_session), (scribe, _)) = crew(&env).await;
    let (requested, _, answers) =
        approved(&env, "Ask Scout.", &[delegate(scout, SCOUT_BRIEF)]).await;
    assert!(
        requested
            .text
            .contains("this bot's AI reports their results"),
        "{}",
        requested.text
    );
    receipt(&answers[0]);

    env.fakes.plan("codex", TOKEN_B, "tools");
    env.fakes.actions(&[delegate(scribe, SCRIBE_BRIEF)]);
    let mark = env.latest().await;
    let running = Env::spawn_pass(&env.chat);
    let requested = wait_in(&env, scout_session, mark, "approval_requested").await;
    assert_eq!(
        (requested.actor_id, requested.bot_id),
        (env.other, scout),
        "asked by Scout for the sponsor"
    );
    for part in [
        "/bots delegate from this chat. Approve only this exact handoff.",
        "may delegate parts of it",
        "part of work that another bot assigned to this bot",
        "Revoking the device that approved the first delegation cancels",
    ] {
        assert!(requested.text.contains(part), "{part:?}: {requested:?}");
    }
    assert!(
        requested
            .text
            .ends_with(&recipients(&[(scribe, "Scribe", SCRIBE_BRIEF)]))
    );
    let decided = env.chat.decide(env.device, requested.approval_id, true);
    assert!(matches!(decided.await, Ok(None)));
    assert_eq!(joined(running).await, Ok(1));
    let answers = answers_of(&env, "bravo");
    let (_, approval, sponsor, ..) = handoff(&env, receipt(&answers[0])).await;
    assert_eq!((approval, sponsor), (requested.approval_id, env.other));
    env.finish().await;
}

/// Cancelling a delegation stops the whole subtree that has not started, and
/// so does stopping a job's turn; that job is reported as cancelled.
#[tokio::test(flavor = "multi_thread")]
async fn cancel_and_stop_reach_the_whole_subtree() {
    let env = Env::start_in(ApprovalMode::Auto).await;
    let ((scout, scout_session), (scribe, scribe_session)) = crew(&env).await;
    let root = receipt(&asked(&env, &[delegate(scout, SCOUT_BRIEF)]).await[0]);
    let child = receipt(&works(&env, TOKEN_B, &[delegate(scribe, SCRIBE_BRIEF)]).await[0]);
    hold(&env, scribe_session, true).await;
    assert_eq!(pass(&env).await, 0, "Scribe's chat is busy");
    assert_eq!(state(&env, root, scout).await, "waiting");
    let cancel = bots(&json!({"op": "cancel", "id": root}));
    let answers = asked(&env, &[cancel.clone(), cancel]).await;
    for answer in &answers {
        assert_eq!(ok_json(answer), json!({"id": root, "cancelled": true}));
    }
    for (id, bot) in [(root, scout), (child, scribe)] {
        assert_eq!(handoff(&env, id).await.0, "cancelled");
        assert_eq!(state(&env, id, bot).await, "cancelled");
    }
    hold(&env, scribe_session, false).await;
    assert_eq!(pass(&env).await, 0);

    // Scout is stopped after it delegated.
    let root = receipt(&asked(&env, &[delegate(scout, SCOUT_BRIEF)]).await[0]);
    env.fakes.plan("codex", TOKEN_B, "loop");
    env.fakes.action(&escaped(&delegate(scribe, SCRIBE_BRIEF)));
    env.fakes.hold_loop();
    let mark = env.latest().await;
    let running = Env::spawn_pass(&env.engine());
    let started = wait_in(&env, scout_session, mark, "ai_started").await;
    stored(&env, 4).await;
    let stop = env.chat.cancel(env.device, scout_session, started.cursor);
    assert_eq!(stop.await, Ok(()));
    assert_eq!(joined(running).await, Ok(1));
    env.fakes.release_loop();
    replies(&env, TOKEN_A).await;
    assert_eq!(state(&env, root, scout).await, "cancelled");
    let report = texts(&env, env.session, "report").await;
    assert_eq!(report.len(), 1, "only of the second delegation");
    assert!(
        report[0].ends_with(&format!("1. Scout (#{scout}): cancelled")),
        "{}",
        report[0]
    );
    assert_eq!(pass(&env).await, 0);
    let open: i64 =
        sqlx::query_scalar("SELECT count(*) FROM croffle.handoffs WHERE state = 'open'")
            .fetch_one(&env.pool)
            .await
            .expect("count open handoffs");
    assert_eq!(open, 0);
    assert!(
        events_in(&env, scribe_session, 0)
            .await
            .iter()
            .all(|event| { !matches!(event.kind.as_str(), "assignment" | "ai_started") })
    );
    env.finish().await;
}

/// A job cut after it handed work on is not repeated: it waits and goes on
/// with the report, also across another restart, and a cut report of its
/// own runs once more before the result goes up.
#[tokio::test(flavor = "multi_thread")]
async fn a_restart_does_not_repeat_a_job_that_waits() {
    let env = Env::start_in(ApprovalMode::Auto).await;
    let ((scout, scout_session), (scribe, _)) = crew(&env).await;
    let root = receipt(&asked(&env, &[delegate(scout, SCOUT_BRIEF)]).await[0]);
    env.fakes.plan("codex", TOKEN_B, "loop");
    env.fakes.action(&escaped(&delegate(scribe, SCRIBE_BRIEF)));
    env.fakes.hold_loop();
    dropped(&env, scout_session, TOKEN_B, 2).await;
    env.fakes.release_loop();
    chat::recover(&env.pool).await.expect("recover");

    env.fakes.plan("codex", TOKEN_B, "reply");
    env.fakes.plan("codex", TOKEN_A, "reply");
    pass(&env).await;
    assert_eq!(state(&env, root, scout).await, "waiting");
    chat::recover(&env.pool).await.expect("recover");
    cut(&env, scout_session, TOKEN_B).await;
    replies(&env, TOKEN_B).await;
    let reports = texts(&env, scout_session, "report").await;
    assert_eq!(reports.len(), 2);
    assert_eq!(reports[1], format!("{RESUMED}{}", reports[0]));
    replies(&env, TOKEN_A).await;
    let report = texts(&env, env.session, "report").await;
    assert_eq!(report.len(), 1);
    assert!(
        report[0].ends_with(quoted(BRAVO_REPLY).trim_end()),
        "{}",
        report[0]
    );
    assert_eq!(state(&env, root, scout).await, "done");
    assert_eq!(texts(&env, scout_session, "assignment").await.len(), 1);
    assert_eq!(pass(&env).await, 0);
    env.finish().await;
}

/// Deleting a bot in the middle of a tree stops what it was part of and
/// everything below; the job above it, whose result never comes, is reported
/// as cancelled. Revoking the sponsor deletes a whole tree.
#[tokio::test(flavor = "multi_thread")]
async fn deleting_a_bot_or_the_sponsor_ends_a_nested_tree() {
    let env = Env::start_in(ApprovalMode::Auto).await;
    let Line {
        scout,
        scribe,
        ranger,
    } = line(&env).await;
    let root = receipt(&asked(&env, &[delegate(scout.0, SCOUT_BRIEF)]).await[0]);
    let second = receipt(&works(&env, TOKEN_B, &[delegate(scribe.0, SCRIBE_BRIEF)]).await[0]);
    let third = receipt(&works(&env, TOKEN_A, &[delegate(ranger.0, RANGER_BRIEF)]).await[0]);
    env.post("/api/bots/delete", &json!({"bot_id": scribe.0}))
        .await
        .assert_json(200, r#"{"ok":true}"#);
    for id in [second, third] {
        assert_eq!(handoff(&env, id).await.0, "cancelled");
    }
    assert_eq!(state(&env, third, ranger.0).await, "cancelled");
    assert_eq!(handoff(&env, root).await.0, "open");
    replies(&env, TOKEN_A).await;
    assert_eq!(state(&env, root, scout.0).await, "cancelled");
    let report = &texts(&env, env.session, "report").await[0];
    assert!(
        report.ends_with(&format!("Scout (#{}): cancelled", scout.0)),
        "{report}"
    );
    assert!(texts(&env, ranger.1, "assignment").await.is_empty());
    assert_eq!(pass(&env).await, 0);

    asked(&env, &[delegate(scout.0, SCOUT_BRIEF)]).await;
    receipt(&works(&env, TOKEN_B, &[delegate(ranger.0, RANGER_BRIEF)]).await[0]);
    Auth::new(env.pool.clone())
        .revoke(env.device)
        .await
        .expect("revoke sponsor");
    for table in ["croffle.handoffs", "croffle.handoff_jobs"] {
        assert_eq!(env.count(table).await, 0, "{table}");
    }
    assert_eq!(pass(&env).await, 0);
    env.finish().await;
}
