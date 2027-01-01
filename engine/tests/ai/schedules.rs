//! Delivery of approved schedules by [`schedule::pass`] against PostgreSQL
//! and the fake vendor CLIs. A reminder approved since reminders wake the
//! AI posts its note as `check_back` and then starts a normal AI turn of
//! the same chat whose `ai_started` names that event; the model reads the
//! note and the user's original request, quoted as past data, and carries
//! on with ordinary tools. A legacy reminder, stored before that, posts
//! its plain text as one `reminder` event and runs no AI, even while its
//! session is busy, until a device approves its upgrade. A due prompt
//! posts `scheduled` and then starts a normal AI turn whose `ai_started`
//! names that event. There is no `user` event, and the model input says
//! the prompt is scheduled or the reminder due and grants nothing. A busy
//! session's prompt or waking reminder waits for a later pass. Each
//! occurrence is delivered once, also
//! across concurrent engines and restarts. Missed repetitions collapse into
//! the next future occurrence, counted from the original due time or, for
//! cron, the next match of the expression. Inside a
//! scheduled turn of manual mode, risky actions still wait for a device,
//! and in either mode it changes no schedule, but may cancel the repeating
//! one that started it. In auto mode a user's reminder is bound to the
//! requesting device without a pending request.
//! The fixtures insert approved rows, legacy reminders unless marked
//! waking, and move due times into the past instead of sleeping until
//! they are due.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use croffle_engine::Fault;
use croffle_engine::ai::{Ai, ModelOverride};
use croffle_engine::auth::{Auth, Kind};
use croffle_engine::channels::Channels;
use croffle_engine::chat::{self, Chat, schedule};
use croffle_engine::config::ApprovalMode;
use croffle_engine::db::PgPool;
use croffle_engine::events::Events;
use croffle_engine::http::{self, AppState};
use croffle_engine::ingress::IngressPolicy;
use croffle_engine::nodes::Hub;
use croffle_proto::v1;
use serde_json::{Value, json};
use tokio::task::JoinHandle;

use crate::fakes::{self, Fakes, TOKEN_A, TOKEN_B};
use crate::support::{RawResponse, TestDb, TestServer, request_with_body};

#[path = "handoffs.rs"]
mod handoffs;
#[path = "jobs.rs"]
mod jobs;
#[path = "notices.rs"]
mod notices;
#[path = "restart.rs"]
mod restart;
#[path = "schedule_archive.rs"]
mod schedule_archive;
#[path = "schedule_new_chat.rs"]
mod schedule_new_chat;
#[path = "schedule_page.rs"]
mod schedule_page;

/// Longest wait for a turn, an approval, or a fake to react.
const WAIT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(50);
const JSON: &str = "Content-Type: application/json";
const DAY: i64 = 24 * 60 * 60;

/// A migrated database, the fake CLIs, the AI runtime over them, a chat,
/// the API served in-process, and two paired devices. `other` approves
/// schedules and decides approvals. The first bot's AI is the fake Codex
/// signed in as `alpha`.
struct Env {
    db: TestDb,
    pool: PgPool,
    fakes: Fakes,
    ai: Ai,
    events: Events,
    chat: Chat,
    server: TestServer,
    device: i64,
    key: String,
    other: i64,
    bot: i64,
    session: i64,
    /// How risky actions and schedules of the turns are decided.
    mode: ApprovalMode,
}

impl Env {
    /// An engine whose risky actions and schedules wait for a device.
    async fn start() -> Self {
        Self::start_in(ApprovalMode::Manual).await
    }

    async fn start_in(mode: ApprovalMode) -> Self {
        let db = TestDb::migrated().await;
        let pool = db.pool().await;
        let fakes = Fakes::new();
        fakes.install();
        let ai = Ai::new(fakes.home())
            .with_bins(fakes.codex(), fakes.claude())
            .with_limits(Duration::from_secs(20), Duration::from_secs(60));
        let state = AppState::with_ai(pool.clone(), ai.clone()).with_approval_mode(mode);
        let events = state.events().clone();
        let chat = Chat::new(pool.clone(), events.clone(), ai.clone(), Hub::default())
            .with_approval_mode(mode);
        let server = TestServer::serve(http::router(state), IngressPolicy::default()).await;
        let auth = Auth::new(pool.clone());
        let mut devices = Vec::new();
        for host in [1, 2] {
            let token = auth.issue(Kind::Device).await.expect("issue pairing token");
            let credentials = auth
                .redeem(
                    &token,
                    Kind::Device,
                    IpAddr::V4(Ipv4Addr::new(192, 0, 2, host)),
                )
                .await
                .expect("redeem pairing token");
            devices.push(credentials);
        }
        let other = devices.pop().expect("second device").id;
        let device = devices.pop().expect("first device");
        let session = chat.create(device.id, "croffle").await.expect("add bot");
        let bot = chat
            .session_bot(device.id, session)
            .await
            .expect("bot of the new session");
        let env = Self {
            db,
            pool,
            fakes,
            ai,
            events,
            chat,
            server,
            device: device.id,
            key: device.key,
            other,
            bot,
            session,
            mode,
        };
        let account = env.account().await;
        env.post(
            "/api/ai/settings",
            &json!({"bot_id": env.bot, "steps": [
                {"provider": "codex", "account_id": account, "model": ""}
            ]}),
        )
        .await
        .assert_json(200, r#"{"ok":true}"#);
        env
    }

    fn addr(&self) -> SocketAddr {
        self.server.addr()
    }

    async fn post(&self, path: &str, body: &Value) -> RawResponse {
        let bearer = format!("Authorization: Bearer {}", self.key);
        request_with_body(
            self.addr(),
            "POST",
            path,
            &[JSON, &bearer],
            &body.to_string(),
        )
        .await
    }

    /// Adds a Codex account that the fake considers signed in as `alpha`.
    async fn account(&self) -> i64 {
        let response = self
            .post(
                "/api/ai/accounts",
                &json!({"provider": "codex", "label": "Main"}),
            )
            .await;
        assert_eq!(response.status, 201, "{response:?}");
        let id = serde_json::from_str::<Value>(&response.body).expect("JSON")["id"]
            .as_i64()
            .expect("numeric account ID");
        let dir: String = sqlx::query_scalar("SELECT dir FROM croffle.ai_accounts WHERE id = $1")
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .expect("read account directory");
        self.fakes.sign_in("codex", &dir, TOKEN_A);
        id
    }

    /// An approved schedule of the first bot's chat, sponsored by `other`.
    /// It is due `offset` seconds from the database clock, truncated to
    /// the second (in the past when negative), in UTC. Answers its ID and
    /// due time in Unix seconds.
    async fn add(
        &self,
        kind: &str,
        body: &str,
        offset: i64,
        recurrence: &str,
        every: Option<i32>,
    ) -> (i64, i64) {
        self.add_from(None, kind, body, offset, recurrence, every)
            .await
    }

    async fn add_from(
        &self,
        turn: Option<i64>,
        kind: &str,
        body: &str,
        offset: i64,
        recurrence: &str,
        every: Option<i32>,
    ) -> (i64, i64) {
        sqlx::query_as(
            "WITH a AS (\
                 INSERT INTO croffle.approvals \
                     (session_id, requested_by, action, state, decided_by, decided_at, ai_turn) \
                 VALUES ($1, $2, $3, 'approved', $4, now(), $10) RETURNING id), \
             t AS (SELECT date_trunc('second', now()) + make_interval(secs => $7) AS due) \
             INSERT INTO croffle.schedules (session_id, device_id, approval_id, kind, body, \
                 due_at, zone, recurrence, every_seconds, local_time, bot_id) \
             SELECT $1, $4, a.id, $5, $6, t.due, 'UTC', $8, $9, \
                    CASE WHEN $8 IN ('daily', 'weekdays', 'weekly') \
                         THEN (t.due AT TIME ZONE 'UTC')::time END, \
                    CASE WHEN $10 IS NOT NULL \
                             THEN (SELECT e.bot_id FROM croffle.events e WHERE e.cursor = $10) \
                         WHEN cardinality(s.members) = 0 THEN s.bot_id END \
             FROM a, t, croffle.sessions s WHERE s.id = $1 \
             RETURNING id, extract(epoch FROM due_at)::bigint",
        )
        .bind(self.session)
        .bind(self.device)
        .bind(format!("/schedule {kind} {recurrence}: {body}"))
        .bind(self.other)
        .bind(kind)
        .bind(body)
        .bind(offset as f64)
        .bind(recurrence)
        .bind(every)
        .bind(turn)
        .fetch_one(&self.pool)
        .await
        .expect("add approved schedule")
    }

    /// Makes schedule `id` a waking reminder that remembers the turn
    /// `original`, as one approved since reminders wake the AI.
    async fn waking(&self, id: i64, original: Option<i64>) {
        sqlx::query("UPDATE croffle.schedules SET wake = true, original_turn = $2 WHERE id = $1")
            .bind(id)
            .bind(original)
            .execute(&self.pool)
            .await
            .expect("make waking");
    }

    /// Whether schedule `id` wakes the AI, the turn whose request it
    /// remembers, and its approving device.
    async fn woken(&self, id: i64) -> Option<(bool, Option<i64>, i64)> {
        sqlx::query_as("SELECT wake, original_turn, device_id FROM croffle.schedules WHERE id = $1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .expect("read schedule")
    }

    /// Moves schedule `id` `seconds` earlier, keeping its grid.
    async fn advance(&self, id: i64, seconds: i64) {
        sqlx::query(
            "UPDATE croffle.schedules \
             SET due_at = due_at - make_interval(secs => $2) WHERE id = $1",
        )
        .bind(id)
        .bind(seconds as f64)
        .execute(&self.pool)
        .await
        .expect("move schedule");
    }

    /// The due time of schedule `id` in Unix seconds, `None` once it is
    /// gone.
    async fn due(&self, id: i64) -> Option<i64> {
        sqlx::query_scalar(
            "SELECT extract(epoch FROM due_at)::bigint FROM croffle.schedules WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .expect("read schedule")
    }

    async fn count(&self, table: &str) -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
            .fetch_one(&self.pool)
            .await
            .expect("count rows")
    }

    /// One delivery pass of this engine.
    async fn pass(&self) -> usize {
        schedule::pass(&self.chat, &Channels::default())
            .await
            .expect("schedule pass")
    }

    /// Runs a pass of `chat` in the background, for passes that wait for
    /// a turn that waits for the test.
    fn spawn_pass(chat: &Chat) -> JoinHandle<Result<usize, Fault>> {
        let chat = chat.clone();
        tokio::spawn(async move { schedule::pass(&chat, &Channels::default()).await })
    }

    /// Another engine over the same database, with its own session lines,
    /// as after a restart or on a second instance.
    fn engine(&self) -> Chat {
        Chat::new(
            self.pool.clone(),
            Events::new(self.pool.clone()),
            self.ai.clone(),
            Hub::default(),
        )
        .with_approval_mode(self.mode)
    }

    async fn latest(&self) -> i64 {
        self.events.latest().await.expect("latest cursor")
    }

    /// Events in the first bot's chat after `after`.
    async fn after(&self, after: i64) -> Vec<v1::Event> {
        let mut all = Vec::new();
        let mut cursor = after;
        loop {
            let page = self.events.page(cursor).await.expect("read events");
            let Some(last) = page.last() else {
                return all;
            };
            cursor = last.cursor;
            all.extend(page.into_iter().filter(|e| e.session_id == self.session));
        }
    }

    /// Sends `text` from the first device in the background.
    fn send(&self, text: &str) -> JoinHandle<Result<(), Fault>> {
        let (chat, device, session) = (self.chat.clone(), self.device, self.session);
        let text = text.to_owned();
        tokio::spawn(async move {
            chat.send(device, session, &text, None, &Channels::default())
                .await
                .map(|_| ())
        })
    }

    /// The first default-session event of `kind` after `after`, once it is
    /// stored.
    async fn wait_for(&self, after: i64, kind: &str) -> v1::Event {
        let deadline = tokio::time::Instant::now() + WAIT;
        loop {
            if let Some(event) = self
                .after(after)
                .await
                .into_iter()
                .find(|event| event.kind == kind)
            {
                return event;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "no {kind} event in time"
            );
            tokio::time::sleep(POLL).await;
        }
    }

    /// The message text of the last Codex turn.
    fn prompt(&self) -> String {
        let line = self.fakes.record("turn-codex-alpha");
        let message: Value = serde_json::from_str(line.trim_end()).expect("JSON turn record");
        message["params"]["input"][0]["text"]
            .as_str()
            .expect("prompt text")
            .to_owned()
    }

    /// Success and text of each answer to the `tools` calls since the
    /// last look, in order.
    fn answers(&self) -> Vec<(bool, String)> {
        let name = "tool-codex-alpha";
        let lines = self.fakes.lines(name);
        let _ = std::fs::remove_file(self.fakes.rec().join(name));
        lines
            .iter()
            .map(|line| {
                let reply: Value = serde_json::from_str(line).expect("JSON tool reply");
                let result = &reply["result"];
                let text = result["contentItems"][0]["text"]
                    .as_str()
                    .expect("tool answer text");
                (result["success"] == json!(true), text.to_owned())
            })
            .collect()
    }

    /// Checks that no table holds a fake token, then drops everything.
    async fn finish(self) {
        fakes::assert_no_secret(&self.pool, &[], &[TOKEN_A, TOKEN_B]).await;
        self.server.stop().await;
        self.pool.close().await;
        self.db.drop_database().await;
    }
}

/// Waits until `count` Codex runs have reached their turn.
async fn wait_runs(env: &Env, count: usize) {
    let deadline = tokio::time::Instant::now() + WAIT;
    while env.fakes.tuning("codex").len() < count {
        assert!(
            tokio::time::Instant::now() < deadline,
            "only {:?} ran in time",
            env.fakes.tuning("codex")
        );
        tokio::time::sleep(POLL).await;
    }
}

async fn joined<T>(task: JoinHandle<T>) -> T {
    tokio::time::timeout(WAIT, task)
        .await
        .expect("task ends in time")
        .expect("task joined")
}

fn kinds(events: &[v1::Event]) -> Vec<&str> {
    events.iter().map(|event| event.kind.as_str()).collect()
}

/// Text of every `reminder` in `events`. Each one is checked to be posted
/// for the first bot by the sponsoring device.
fn reminders(env: &Env, events: &[v1::Event]) -> Vec<String> {
    events
        .iter()
        .filter(|event| event.kind == "reminder")
        .map(|event| {
            assert_eq!(
                (event.bot_id, event.actor_id, event.approval_id),
                (env.bot, env.other, 0),
                "{event:?}"
            );
            event.text.clone()
        })
        .collect()
}

/// Asserts that `events` hold one `check_back` of the first bot with
/// `note`, by `actor`, directly followed by the `ai_started` that names
/// it, and neither a `user` nor a `reminder` event.
fn woke(env: &Env, events: &[v1::Event], actor: i64, note: &str) {
    let at = events
        .iter()
        .position(|event| event.kind == "check_back")
        .expect("check-back");
    let (back, started) = (&events[at], &events[at + 1]);
    assert_eq!(
        (
            back.bot_id,
            back.actor_id,
            back.approval_id,
            back.text.as_str()
        ),
        (env.bot, actor, 0, note),
        "{events:?}"
    );
    assert_eq!(
        (
            started.kind.as_str(),
            started.bot_id,
            started.actor_id,
            started.text.clone()
        ),
        ("ai_started", env.bot, actor, back.cursor.to_string())
    );
    let kinds = kinds(events);
    assert_eq!(
        kinds.iter().filter(|&&kind| kind == "check_back").count(),
        1,
        "{events:?}"
    );
    assert!(
        !kinds.contains(&"user") && !kinds.contains(&"reminder"),
        "{events:?}"
    );
}

/// Whether `prompt` quotes `request` line by line as the original request.
fn quotes(prompt: &str, request: &str) -> bool {
    let quoted: Vec<String> = request.lines().map(|line| format!("> {line}")).collect();
    prompt.contains(&format!("\n{}", quoted.join("\n")))
}

#[tokio::test]
async fn bot_delete_cancels_due_and_future_schedules_before_delivery() {
    let env = Env::start().await;
    let (due, _) = env.add("reminder", "Standup", -1, "daily", None).await;
    let (future, _) = env
        .add("prompt", "Write a report", 3600, "once", None)
        .await;
    env.post("/api/bots/delete", &json!({"bot_id": env.bot}))
        .await
        .assert_json(200, r#"{"ok":true}"#);

    assert_eq!(env.due(due).await, None);
    assert_eq!(env.due(future).await, None);
    let after = env.latest().await;
    assert_eq!(
        schedule::pass(&env.engine(), &Channels::default()).await,
        Ok(0)
    );
    assert_eq!(env.latest().await, after);
    env.finish().await;
}

/// A due reminder is posted once as plain text with no AI, while a future
/// one waits. Neither a second pass, a restarted engine, nor two engines
/// passing at once deliver anything twice. A revoked sponsor's schedules
/// are gone.
#[tokio::test(flavor = "multi_thread")]
async fn due_reminders_post_once_without_ai() {
    let env = Env::start().await;
    let before = env.latest().await;
    let (due, _) = env
        .add("reminder", "Stretch your legs", -5, "once", None)
        .await;
    let (later, later_at) = env.add("reminder", "Not yet", 3600, "once", None).await;

    assert_eq!(env.pass().await, 1);
    let events = env.after(before).await;
    assert_eq!(kinds(&events), ["reminder"], "{events:?}");
    assert_eq!(reminders(&env, &events), ["Stretch your legs"]);
    assert_eq!(env.due(due).await, None, "a delivered one-off is gone");
    assert_eq!(env.due(later).await, Some(later_at), "a future one waits");
    assert!(env.fakes.tuning("codex").is_empty(), "no AI ran");

    // Delivered once: neither this engine again nor a restarted one
    // posts it again.
    assert_eq!(env.pass().await, 0);
    chat::recover(&env.pool).await.expect("recover");
    let restarted = env.engine();
    assert_eq!(
        schedule::pass(&restarted, &Channels::default()).await,
        Ok(0)
    );
    assert_eq!(env.after(before).await.len(), 1);

    // Two engines passing at once deliver every occurrence exactly once.
    for round in 0..3 {
        let before = env.latest().await;
        let texts: Vec<String> = (0..5).map(|n| format!("round {round} #{n}")).collect();
        for text in &texts {
            env.add("reminder", text, -1, "once", None).await;
        }
        let second = env.engine();
        let channels = Channels::default();
        let (one, two) = tokio::join!(
            schedule::pass(&env.chat, &channels),
            schedule::pass(&second, &channels),
        );
        assert_eq!(one.expect("first pass") + two.expect("second pass"), 5);
        let mut posted = reminders(&env, &env.after(before).await);
        posted.sort();
        assert_eq!(posted, texts);
    }
    assert_eq!(
        env.count("croffle.schedules").await,
        1,
        "only the future one"
    );

    // Revoking the approving device removes the schedules it approved.
    let before = env.latest().await;
    env.add("reminder", "Sponsor gone", -1, "daily", None).await;
    Auth::new(env.pool.clone())
        .revoke(env.other)
        .await
        .expect("revoke sponsor");
    assert_eq!(env.count("croffle.schedules").await, 0);
    assert_eq!(env.pass().await, 0);
    assert!(env.after(before).await.is_empty());
    env.finish().await;
}

/// A repeating schedule that missed several occurrences, as while the
/// engine was down, is delivered once on the next pass. It then moves to
/// its first future occurrence, counted from the original due time with
/// no drift.
#[tokio::test(flavor = "multi_thread")]
async fn missed_repetitions_collapse_into_the_next_occurrence() {
    let env = Env::start().await;
    let before = env.latest().await;
    let (daily, daily_at) = env
        .add("reminder", "daily", -(3 * DAY + 3600), "daily", None)
        .await;
    let (weekly, weekly_at) = env
        .add("reminder", "weekly", -(20 * DAY), "weekly", None)
        .await;
    let (every, every_at) = env
        .add("reminder", "interval", -1000, "interval", Some(900))
        .await;

    // As on startup: open turns recovered, then a fresh engine passes.
    chat::recover(&env.pool).await.expect("recover");
    let restarted = env.engine();
    assert_eq!(
        schedule::pass(&restarted, &Channels::default()).await,
        Ok(3)
    );
    let mut posted = reminders(&env, &env.after(before).await);
    posted.sort();
    assert_eq!(posted, ["daily", "interval", "weekly"], "one each");
    assert_eq!(env.due(daily).await, Some(daily_at + 4 * DAY));
    assert_eq!(env.due(weekly).await, Some(weekly_at + 21 * DAY));
    assert_eq!(env.due(every).await, Some(every_at + 1800));

    assert_eq!(env.pass().await, 0, "nothing more is due");
    assert_eq!(env.after(before).await.len(), 3);
    assert!(env.fakes.tuning("codex").is_empty(), "no AI ran");
    env.finish().await;
}

/// A due prompt posts `scheduled` with its text and runs a normal AI turn
/// of the bot. That turn's `ai_started` names the `scheduled` event, and
/// no `user` event is stored. The model gets the prompt marked as
/// scheduled, not as a new user message. The pass returns once the turn
/// has ended, and the occurrence is never run again.
#[tokio::test(flavor = "multi_thread")]
async fn due_prompts_run_a_turn_without_a_user_message() {
    let env = Env::start().await;
    let body = "Summarize this week's deployments.";
    let (id, _) = env.add("prompt", body, -1, "once", None).await;
    let before = env.latest().await;

    assert_eq!(env.pass().await, 1);
    let events = env.after(before).await;
    let (scheduled, started) = (&events[0], &events[1]);
    assert_eq!(
        (scheduled.kind.as_str(), scheduled.text.as_str()),
        ("scheduled", body),
        "{events:?}"
    );
    assert_eq!(
        (started.kind.as_str(), started.text.clone()),
        ("ai_started", scheduled.cursor.to_string())
    );
    assert_eq!(kinds(&events).last(), Some(&"assistant"), "{events:?}");
    assert!(!kinds(&events).contains(&"user"), "{events:?}");
    for event in &events {
        assert_eq!(
            (event.bot_id, event.actor_id),
            (env.bot, env.other),
            "{event:?}"
        );
    }
    assert_eq!(env.prompt(), format!("{}{body}", schedule::PROMPT_PREFIX));
    assert_eq!(env.fakes.tuning("codex"), ["alpha - - -"]);
    assert_eq!(env.due(id).await, None);
    let (turn, lease): (Option<i64>, Option<i64>) =
        sqlx::query_as("SELECT ai_turn, lease FROM croffle.sessions WHERE id = $1")
            .bind(env.session)
            .fetch_one(&env.pool)
            .await
            .expect("read session");
    assert_eq!((turn, lease), (None, None), "the session is free again");

    assert_eq!(env.pass().await, 0);
    assert_eq!(env.after(before).await.len(), events.len());
    assert_eq!(env.fakes.tuning("codex").len(), 1, "run once");
    env.finish().await;
}

/// While a user's turn runs, a due reminder is posted at once. A due
/// prompt stays as it was, nothing of it is stored, and later passes
/// retry it. Once the turn has ended, the prompt runs.
#[tokio::test(flavor = "multi_thread")]
async fn busy_sessions_get_reminders_now_and_prompts_later() {
    let env = Env::start().await;
    env.fakes.plan("codex", TOKEN_A, "gate");
    let before = env.latest().await;
    let user = env.send("deploy the release");
    let started = env.wait_for(before, "ai_started").await;

    let (reminder, _) = env.add("reminder", "Standup now", -1, "once", None).await;
    let (prompt, prompt_at) = env
        .add("prompt", "Check the build", -1, "interval", Some(3600))
        .await;
    let mark = env.latest().await;
    assert_eq!(env.pass().await, 1, "only the reminder");
    assert_eq!(env.pass().await, 0, "the prompt still waits");
    let events = env.after(mark).await;
    assert_eq!(kinds(&events), ["reminder"], "{events:?}");
    assert_eq!(reminders(&env, &events), ["Standup now"]);
    assert_eq!(env.due(reminder).await, None);
    assert_eq!(env.due(prompt).await, Some(prompt_at), "left as it was");
    let turn: Option<i64> =
        sqlx::query_scalar("SELECT ai_turn FROM croffle.sessions WHERE id = $1")
            .bind(env.session)
            .fetch_one(&env.pool)
            .await
            .expect("read session");
    assert_eq!(turn, Some(started.cursor), "the user's turn kept running");

    env.fakes.plan("codex", TOKEN_A, "reply");
    env.fakes.open_gate();
    assert_eq!(joined(user).await, Ok(()));
    let mark = env.latest().await;
    assert_eq!(env.pass().await, 1);
    let events = env.after(mark).await;
    assert_eq!(
        (events[0].kind.as_str(), events[0].text.as_str()),
        ("scheduled", "Check the build")
    );
    assert_eq!(events[1].text, events[0].cursor.to_string());
    assert_eq!(kinds(&events).last(), Some(&"assistant"), "{events:?}");
    assert!(!kinds(&events).contains(&"user"));
    assert_eq!(env.due(prompt).await, Some(prompt_at + 3600));
    env.finish().await;
}

/// A scheduled turn has no permissions beyond those of an ordinary turn.
/// Its risky action waits for a device's decision like any other, and a
/// denial refuses it. It may cancel schedules of its chat: any, and the
/// repeating one that started it, whose ID it reads.
#[tokio::test(flavor = "multi_thread")]
async fn scheduled_turns_bypass_no_approval() {
    let env = Env::start().await;
    let (id, _) = env
        .add("prompt", "Clean the build directory", -1, "daily", None)
        .await;
    let (other, _) = env
        .add("prompt", "Write the daily report", DAY, "daily", None)
        .await;
    let own = format!(r#"/schedule {{"op":"cancel","id":{id}}}"#);
    env.fakes.plan("codex", TOKEN_A, "tools");
    env.fakes.actions(&[
        "/run rm -rf build".to_owned(),
        format!("/schedule {}", json!({"op": "cancel", "id": other})),
        own.clone(),
    ]);
    let before = env.latest().await;
    let pass = Env::spawn_pass(&env.chat);

    let requested = env.wait_for(before, "approval_requested").await;
    let turn = env.wait_for(before, "ai_started").await.cursor;
    assert_eq!(requested.text, "/run rm -rf build");
    assert_eq!(requested.actor_id, env.other);
    let (ai_turn, state): (Option<i64>, String) =
        sqlx::query_as("SELECT ai_turn, state FROM croffle.approvals WHERE id = $1")
            .bind(requested.approval_id)
            .fetch_one(&env.pool)
            .await
            .expect("read approval");
    assert_eq!((ai_turn, state.as_str()), (Some(turn), "pending"));
    assert!(!pass.is_finished(), "the turn waits for a decision");

    let decided = env
        .chat
        .decide(env.device, requested.approval_id, false)
        .await;
    assert!(matches!(decided, Ok(None)), "{decided:?}");
    assert_eq!(joined(pass).await, Ok(1));
    let events = env.after(before).await;
    assert_eq!(kinds(&events).last(), Some(&"assistant"), "{events:?}");
    let answers = env.answers();
    assert_eq!(answers.len(), 3, "{answers:?}");
    assert_eq!(answers[0], (false, "forbidden".to_owned()));
    assert!(answers[1].0 && answers[2].0, "{answers:?}");
    let prompt = env.prompt();
    assert!(prompt.starts_with(schedule::PROMPT_PREFIX), "{prompt}");
    assert!(prompt.contains(&own), "{prompt}");
    assert!(
        prompt.ends_with("\n\nClean the build directory"),
        "{prompt}"
    );
    let approvals: Vec<i64> =
        sqlx::query_scalar("SELECT id FROM croffle.approvals WHERE ai_turn = $1")
            .bind(turn)
            .fetch_all(&env.pool)
            .await
            .expect("read approvals");
    assert_eq!(approvals, [requested.approval_id], "nothing else asked");
    assert_eq!(env.due(id).await, None, "cancelled");
    assert_eq!(env.due(other).await, None, "cancelled");
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scheduled_turn_may_rename_the_bot() {
    let env = Env::start_in(ApprovalMode::Auto).await;
    let soul: i64 =
        sqlx::query_scalar("SELECT soul_document_id FROM croffle.bot_contexts WHERE bot_id = $1")
            .bind(env.bot)
            .fetch_one(&env.pool)
            .await
            .expect("SOUL");
    env.add("prompt", "Write the weekly report", -1, "once", None)
        .await;
    let rename = json!({"op":"edit","id":soul,"version":1,"bot_name":"Changed",
        "content":"I am Changed."});
    env.fakes.plan("codex", TOKEN_A, "tools");
    env.fakes.actions(&[format!("/doc {rename}")]);
    assert_eq!(env.pass().await, 1);
    assert_eq!(env.fakes.lines("web-codex-alpha"), ["live"]);
    let answers = env.answers();
    assert_eq!(answers.len(), 1);
    assert!(answers[0].0, "{answers:?}");
    let name: String = sqlx::query_scalar("SELECT name FROM croffle.bots WHERE id = $1")
        .bind(env.bot)
        .fetch_one(&env.pool)
        .await
        .expect("read name");
    assert_eq!(name, "Changed");
    env.finish().await;
}

/// A scheduled turn asks like the user's own: it waits, and gets the answer
/// of a device as the result of its call.
#[tokio::test(flavor = "multi_thread")]
async fn a_scheduled_turn_asks_and_is_answered() {
    let env = Env::start().await;
    env.add("prompt", "Write the weekly report", -1, "once", None)
        .await;
    let prompt = json!({"title": "Report", "questions": [
        {"id": "tone", "type": "text", "title": "Which tone?"}
    ]});
    env.fakes.plan("codex", TOKEN_A, "tools");
    env.fakes.actions(&[format!("/ask {prompt}")]);
    let before = env.latest().await;
    let pass = Env::spawn_pass(&env.chat);
    let asked = env.wait_for(before, "ask_requested").await;
    assert!(env.answers().is_empty());
    let answer = json!({"request_id": asked.text, "status": "answered",
        "answers": {"tone": {"state": "answered", "value": "Dry"}}});
    let sent = env.post("/api/asking", &answer).await;
    assert_eq!(sent.status, 200, "{sent:?}");
    assert_eq!(joined(pass).await, Ok(1));
    let events = env.after(before).await;
    assert_eq!(kinds(&events).last(), Some(&"assistant"), "{events:?}");
    let answers = env.answers();
    assert_eq!(answers.len(), 1, "{answers:?}");
    let told: Value = serde_json::from_str(&answers[0].1).expect("JSON result");
    assert_eq!(told, answer);
    env.finish().await;
}

/// A reminder that a user asked for through `/schedule` and a device
/// approved is due `after_seconds` after the approval and remembers the
/// turn that asked. It is not delivered before then. When due, its note is
/// stored as `check_back`, never as a `user` message, and the bot of the
/// same chat runs one turn that reads the note and the user's original
/// request, quoted as past data. That turn carries on with ordinary
/// tools: a task is added, a risky action still waits for a device that
/// refuses it, and the reminder that woke it is over.
#[tokio::test(flavor = "multi_thread")]
async fn an_approved_reminder_wakes_its_chat_when_due() {
    let env = Env::start().await;
    let note = "Call the bank about the card";
    let asked = "Remind me in ten minutes to call the bank.\nI need to ask about the card.";
    let create = json!({"op": "create", "kind": "reminder", "text": note, "after_seconds": 600});
    env.fakes.plan("codex", TOKEN_A, "tools");
    env.fakes.actions(&[format!("/schedule {create}")]);
    let before = env.latest().await;
    let user = env.send(asked);
    let requested = env.wait_for(before, "approval_requested").await;
    let turn = env.wait_for(before, "ai_started").await.cursor;
    assert!(
        requested.text.contains(note),
        "the approval shows the text: {}",
        requested.text
    );
    let decided = env
        .chat
        .decide(env.other, requested.approval_id, true)
        .await;
    assert!(matches!(decided, Ok(None)), "{decided:?}");
    assert_eq!(joined(user).await, Ok(()));
    let answers = env.answers();
    assert_eq!(answers.len(), 1, "{answers:?}");
    assert!(answers[0].0, "created: {answers:?}");
    let created: Value = serde_json::from_str(&answers[0].1).expect("JSON answer");
    assert_eq!(
        (
            &created["kind"],
            &created["text"],
            &created["zone"],
            &created["repeat"],
            &created["wake"]
        ),
        (
            &json!("reminder"),
            &json!(note),
            &json!("UTC"),
            &json!("once"),
            &json!(true)
        )
    );
    let id = created["id"].as_i64().expect("schedule ID");
    let (approval, delay): (i64, f64) = sqlx::query_as(
        "SELECT s.approval_id, extract(epoch FROM s.due_at - a.decided_at)::float8 \
         FROM croffle.schedules s JOIN croffle.approvals a ON a.id = s.approval_id \
         WHERE s.id = $1",
    )
    .bind(id)
    .fetch_one(&env.pool)
    .await
    .expect("read schedule");
    assert_eq!(approval, requested.approval_id);
    assert_eq!(env.woken(id).await, Some((true, Some(turn), env.other)));
    assert!(
        (599.0..=601.0).contains(&delay),
        "due {delay}s after approval"
    );

    let mark = env.latest().await;
    assert_eq!(env.pass().await, 0, "not due yet");
    env.advance(id, 601).await;
    let task = json!({"op": "create", "title": note});
    env.fakes.actions(&[
        format!("/task {task}"),
        "/run rm -rf build".to_owned(),
        format!("/schedule {}", json!({"op": "cancel", "id": id})),
    ]);
    let pass = Env::spawn_pass(&env.chat);
    let risky = env.wait_for(mark, "approval_requested").await;
    assert_eq!(
        (risky.text.as_str(), risky.actor_id),
        ("/run rm -rf build", env.other)
    );
    assert!(!pass.is_finished(), "the turn waits for a decision");
    let decided = env.chat.decide(env.device, risky.approval_id, false).await;
    assert!(matches!(decided, Ok(None)), "{decided:?}");
    assert_eq!(joined(pass).await, Ok(1));

    let events = env.after(mark).await;
    woke(&env, &events, env.other, note);
    assert_eq!(kinds(&events).last(), Some(&"assistant"), "{events:?}");
    let answers = env.answers();
    assert_eq!(answers.len(), 3, "{answers:?}");
    assert!(answers[0].0, "the task is added: {answers:?}");
    let added: Value = serde_json::from_str(&answers[0].1).expect("JSON task");
    assert_eq!(
        (&added["title"], &added["state"]),
        (&json!(note), &json!("pending"))
    );
    assert_eq!(
        answers[1..],
        [
            (false, "forbidden".to_owned()),
            (false, "invalid".to_owned())
        ],
        "a refused risky action, and a reminder that is gone"
    );
    let prompt = env.prompt();
    assert!(prompt.starts_with(schedule::CHECK_BACK_PREFIX), "{prompt}");
    assert!(prompt.contains("(repeat once)"), "{prompt}");
    assert!(!prompt.contains("This is schedule"), "{prompt}");
    assert!(
        prompt.contains(&format!("\n\nApproved note:\n{note}")),
        "{prompt}"
    );
    assert!(quotes(&prompt, asked), "{prompt}");
    assert_eq!(env.due(id).await, None);
    assert_eq!(env.pass().await, 0);
    assert_eq!(env.after(mark).await.len(), events.len());
    env.finish().await;
}

/// In auto mode the 60-second reminder a user asks for is stored at once:
/// no approval is requested or pending, and its approved row binds the
/// requesting device, the turn, and the time of the call. When due it
/// checks back once in the same chat for that device, quoting the request.
#[tokio::test(flavor = "multi_thread")]
async fn an_auto_reminder_is_bound_to_the_requesting_device() {
    let env = Env::start_in(ApprovalMode::Auto).await;
    let create =
        json!({"op": "create", "kind": "reminder", "text": "Drink water", "after_seconds": 60});
    env.fakes.plan("codex", TOKEN_A, "tools");
    env.fakes.actions(&[format!("/schedule {create}")]);
    let before = env.latest().await;
    assert_eq!(
        joined(env.send("remind me to drink water in a minute")).await,
        Ok(())
    );
    let answers = env.answers();
    assert_eq!(answers.len(), 1, "{answers:?}");
    assert!(answers[0].0, "created: {answers:?}");
    let created: Value = serde_json::from_str(&answers[0].1).expect("JSON answer");
    let id = created["id"].as_i64().expect("schedule ID");
    let events = env.after(before).await;
    let turn = events
        .iter()
        .find(|event| event.kind == "ai_started")
        .expect("turn")
        .cursor;
    let tools: Vec<(&str, i64, i64, &str)> = events
        .iter()
        .filter(|event| ["ai_tool", "result", "error"].contains(&event.kind.as_str()))
        .map(|event| {
            (
                event.kind.as_str(),
                event.approval_id,
                event.actor_id,
                event.text.as_str(),
            )
        })
        .collect();
    assert_eq!(
        tools,
        [
            ("ai_tool", 0, env.device, "/schedule create"),
            ("result", 0, env.device, "ok"),
        ]
    );
    assert!(
        events
            .iter()
            .all(|event| !event.kind.starts_with("approval_")),
        "{events:?}"
    );

    let (device, state, requested_by, decided_by, ai_turn, action, delay): (
        i64,
        String,
        i64,
        Option<i64>,
        Option<i64>,
        String,
        f64,
    ) = sqlx::query_as(
        "SELECT s.device_id, a.state, a.requested_by, a.decided_by, a.ai_turn, a.action, \
                extract(epoch FROM s.due_at - a.decided_at)::float8 \
         FROM croffle.schedules s JOIN croffle.approvals a ON a.id = s.approval_id \
         WHERE s.id = $1",
    )
    .bind(id)
    .fetch_one(&env.pool)
    .await
    .expect("read schedule");
    assert_eq!(
        (device, state.as_str(), requested_by, decided_by, ai_turn),
        (
            env.device,
            "approved",
            env.device,
            Some(env.device),
            Some(turn)
        )
    );
    assert!(
        action.contains("\nafter: 60 seconds from approval\n") && action.ends_with("\nDrink water"),
        "{action}"
    );
    assert!(
        (60.0..=61.0).contains(&delay),
        "due {delay}s after the call"
    );
    let pending: i64 =
        sqlx::query_scalar("SELECT count(*) FROM croffle.approvals WHERE state = 'pending'")
            .fetch_one(&env.pool)
            .await
            .expect("count pending");
    assert_eq!(pending, 0);

    assert_eq!(created["wake"], true);
    assert_eq!(env.woken(id).await, Some((true, Some(turn), env.device)));

    assert_eq!(env.pass().await, 0, "not due yet");
    sqlx::query("UPDATE croffle.schedules SET due_at = now() - interval '1 second' WHERE id = $1")
        .bind(id)
        .execute(&env.pool)
        .await
        .expect("make due");
    env.fakes.plan("codex", TOKEN_A, "reply");
    let mark = env.latest().await;
    assert_eq!(env.pass().await, 1);
    let events = env.after(mark).await;
    woke(&env, &events, env.device, "Drink water");
    assert_eq!(kinds(&events).last(), Some(&"assistant"), "{events:?}");
    let prompt = env.prompt();
    assert!(prompt.starts_with(schedule::CHECK_BACK_PREFIX), "{prompt}");
    assert!(
        prompt.contains("\n\nApproved note:\nDrink water"),
        "{prompt}"
    );
    assert!(
        quotes(&prompt, "remind me to drink water in a minute"),
        "{prompt}"
    );
    assert_eq!(env.due(id).await, None);
    assert_eq!(env.pass().await, 0);
    assert_eq!(env.after(mark).await.len(), events.len());
    env.finish().await;
}

/// The original request a reminder quotes is the message of the turn that
/// asked for it, also when that message waited in the chat's line behind
/// another turn while a later message arrived before it ran. Each message
/// has a model choice of its own, so none steers the turn before it.
#[tokio::test(flavor = "multi_thread")]
async fn a_queued_request_is_quoted_from_its_own_turn() {
    let env = Env::start().await;
    env.fakes.plan("codex", TOKEN_A, "gate");
    let before = env.latest().await;
    let enqueue = |text: &'static str, model: Option<&'static str>| {
        let chat = env.chat.clone();
        let ticket = chat.queue(env.session).expect("queue message");
        let device = env.device;
        tokio::spawn(async move {
            let model = model.map(|model| {
                ModelOverride::new("codex", model, None, false, None, None).expect("valid override")
            });
            chat.send_queued(ticket, device, text, model.as_ref(), &Channels::default())
                .await
                .map(|_| ())
        })
    };
    let first = enqueue("deploy the release", Some("gpt-fake-1"));
    env.wait_for(before, "ai_started").await;
    wait_runs(&env, 1).await;
    let asked = "Remind me to read the release notes in ten minutes.";
    let mark = env.latest().await;
    let queued = enqueue(asked, None);
    let user = env.wait_for(mark, "user").await;
    assert_eq!(user.text, asked);
    let later = "unrelated: what is for lunch?";
    let mark = env.latest().await;
    let last = enqueue(later, Some("gpt-fake-2"));
    env.wait_for(mark, "user").await;

    let create =
        json!({"op": "create", "kind": "reminder", "text": "Release notes", "after_seconds": 600});
    env.fakes.plan("codex", TOKEN_A, "tools");
    env.fakes.actions(&[format!("/schedule {create}")]);
    env.fakes.open_gate();
    let requested = env.wait_for(mark, "approval_requested").await;
    env.fakes.plan("codex", TOKEN_A, "reply");
    let decided = env
        .chat
        .decide(env.other, requested.approval_id, true)
        .await;
    assert!(matches!(decided, Ok(None)), "{decided:?}");
    for message in [first, queued, last] {
        assert_eq!(joined(message).await, Ok(()));
    }
    let answers = env.answers();
    assert_eq!(answers.len(), 1, "{answers:?}");
    let created: Value = serde_json::from_str(&answers[0].1).expect("JSON answer");
    let id = created["id"].as_i64().expect("schedule ID");
    let turn: i64 = sqlx::query_scalar("SELECT ai_turn FROM croffle.approvals WHERE id = $1")
        .bind(requested.approval_id)
        .fetch_one(&env.pool)
        .await
        .expect("read approval");
    let started = env
        .after(user.cursor)
        .await
        .into_iter()
        .find(|event| event.cursor == turn)
        .expect("the asking turn");
    assert_eq!(started.text, user.cursor.to_string(), "the queued message");
    assert_eq!(env.woken(id).await, Some((true, Some(turn), env.other)));

    env.advance(id, 601).await;
    let mark = env.latest().await;
    assert_eq!(env.pass().await, 1);
    woke(&env, &env.after(mark).await, env.other, "Release notes");
    let prompt = env.prompt();
    assert!(quotes(&prompt, asked), "{prompt}");
    assert!(!prompt.contains(later), "{prompt}");
    assert!(!prompt.contains("deploy the release"), "{prompt}");
    env.finish().await;
}

/// While a user's turn runs, a due legacy reminder is posted at once, but
/// a waking one waits, also for another engine, and nothing of it is
/// stored. Once the chat is free, two engines passing at once start its
/// check-back exactly once. A check-back cut off as the engine stops is
/// failed on restart and never run again.
#[tokio::test(flavor = "multi_thread")]
async fn waking_reminders_wait_for_a_free_chat_and_run_once() {
    let env = Env::start().await;
    env.fakes.plan("codex", TOKEN_A, "gate");
    let before = env.latest().await;
    let user = env.send("deploy the release");
    env.wait_for(before, "ai_started").await;
    let (plain, _) = env.add("reminder", "Standup now", -1, "once", None).await;
    let (id, due_at) = env
        .add("reminder", "Check the deploy", -1, "interval", Some(3600))
        .await;
    env.waking(id, None).await;
    let mark = env.latest().await;
    assert_eq!(env.pass().await, 1, "only the legacy reminder");
    assert_eq!(
        schedule::pass(&env.engine(), &Channels::default()).await,
        Ok(0),
        "another engine waits too"
    );
    let events = env.after(mark).await;
    assert_eq!(kinds(&events), ["reminder"], "{events:?}");
    assert_eq!(reminders(&env, &events), ["Standup now"]);
    assert_eq!(env.due(plain).await, None);
    assert_eq!(env.due(id).await, Some(due_at), "left as it was");

    env.fakes.plan("codex", TOKEN_A, "reply");
    env.fakes.open_gate();
    assert_eq!(joined(user).await, Ok(()));
    let mark = env.latest().await;
    let second = env.engine();
    let channels = Channels::default();
    let (one, two) = tokio::join!(
        schedule::pass(&env.chat, &channels),
        schedule::pass(&second, &channels),
    );
    assert_eq!(one.expect("first pass") + two.expect("second pass"), 1);
    let events = env.after(mark).await;
    woke(&env, &events, env.other, "Check the deploy");
    assert_eq!(kinds(&events).last(), Some(&"assistant"), "{events:?}");
    assert!(
        !env.prompt().contains("\n> "),
        "no original request to quote"
    );
    assert_eq!(env.due(id).await, Some(due_at + 3600));
    assert_eq!(env.pass().await, 0);
    assert_eq!(
        env.fakes.tuning("codex").len(),
        2,
        "the user and one check-back"
    );

    // The next occurrence's turn is dropped mid-run, as by a stop.
    env.advance(id, 3600).await;
    env.fakes.plan("codex", TOKEN_A, "hang");
    let mark = env.latest().await;
    let pass = Env::spawn_pass(&env.chat);
    wait_runs(&env, 3).await;
    pass.abort();
    assert!(
        tokio::time::timeout(WAIT, pass)
            .await
            .expect("pass stops in time")
            .is_err(),
        "aborted"
    );
    chat::recover(&env.pool).await.expect("recover");
    let restarted = env.engine();
    assert_eq!(
        schedule::pass(&restarted, &Channels::default()).await,
        Ok(0)
    );
    let events = env.after(mark).await;
    woke(&env, &events, env.other, "Check the deploy");
    let ended = events.last().expect("ending");
    assert_eq!(
        (ended.kind.as_str(), ended.text.as_str()),
        ("ai_failed", chat::INTERRUPTED),
        "{events:?}"
    );
    assert_eq!(env.due(id).await, Some(due_at + 3600), "spent");
    env.finish().await;
}

/// A repeating waking reminder that missed several occurrences checks back
/// once and moves to its first future occurrence on the original grid. The
/// turn reads how to cancel it. Without a remembered request it quotes
/// nothing.
#[tokio::test(flavor = "multi_thread")]
async fn missed_waking_repetitions_check_back_once() {
    let env = Env::start().await;
    let (id, due_at) = env
        .add(
            "reminder",
            "Water the plants",
            -(3 * DAY + 3600),
            "daily",
            None,
        )
        .await;
    env.waking(id, None).await;
    let before = env.latest().await;
    assert_eq!(env.pass().await, 1);
    let events = env.after(before).await;
    woke(&env, &events, env.other, "Water the plants");
    assert_eq!(kinds(&events).last(), Some(&"assistant"), "{events:?}");
    let prompt = env.prompt();
    assert!(prompt.starts_with(schedule::CHECK_BACK_PREFIX), "{prompt}");
    assert!(prompt.contains("(repeat daily)"), "{prompt}");
    let cancel = format!(r#"/schedule {{"op":"cancel","id":{id}}}"#);
    assert!(prompt.contains(&cancel), "{prompt}");
    assert!(
        prompt.ends_with("\n\nApproved note:\nWater the plants"),
        "{prompt}"
    );
    assert_eq!(env.due(id).await, Some(due_at + 4 * DAY));
    assert_eq!(env.pass().await, 0, "nothing more is due");
    assert_eq!(env.after(before).await.len(), events.len());
    assert_eq!(env.fakes.tuning("codex").len(), 1, "run once");
    env.finish().await;
}

/// A cron reminder the bot created through `/schedule` that missed several
/// matches, as while the engine was down, checks back once after the
/// restart and moves to the first match of its expression after now.
#[tokio::test(flavor = "multi_thread")]
async fn missed_cron_matches_check_back_once() {
    let env = Env::start_in(ApprovalMode::Auto).await;
    // Daily at an hour 11 to 12 hours ahead, so that no match falls into
    // the test itself.
    let hour: i32 = sqlx::query_scalar(
        "SELECT extract(hour FROM (now() + interval '12 hours') AT TIME ZONE 'Asia/Seoul')::int",
    )
    .fetch_one(&env.pool)
    .await
    .expect("read clock");
    let cron = format!("0 {hour} * * *");
    let asked = "Remind me every day to water the plants.";
    let create = json!({"op": "create", "kind": "reminder", "text": "Water the plants",
                        "repeat": "cron", "cron": cron, "zone": "Asia/Seoul"});
    env.fakes.plan("codex", TOKEN_A, "tools");
    env.fakes.actions(&[format!("/schedule {create}")]);
    assert_eq!(joined(env.send(asked)).await, Ok(()));
    let answers = env.answers();
    assert_eq!(answers.len(), 1, "{answers:?}");
    assert!(answers[0].0, "created: {answers:?}");
    let created: Value = serde_json::from_str(&answers[0].1).expect("JSON answer");
    let id = created["id"].as_i64().expect("schedule ID");
    let due_at = env.due(id).await.expect("stored");
    assert_eq!(env.pass().await, 0, "not due yet");

    // Three matches passed while no engine ran.
    env.advance(id, 3 * DAY).await;
    env.fakes.plan("codex", TOKEN_A, "reply");
    let mark = env.latest().await;
    chat::recover(&env.pool).await.expect("recover");
    let restarted = env.engine();
    assert_eq!(
        schedule::pass(&restarted, &Channels::default()).await,
        Ok(1)
    );
    let events = env.after(mark).await;
    woke(&env, &events, env.device, "Water the plants");
    assert_eq!(kinds(&events).last(), Some(&"assistant"), "{events:?}");
    let prompt = env.prompt();
    assert!(
        prompt.contains(&format!("(repeat cron \"{cron}\"")),
        "{prompt}"
    );
    assert!(
        prompt.contains("\n\nApproved note:\nWater the plants"),
        "{prompt}"
    );
    assert!(quotes(&prompt, asked), "{prompt}");
    assert_eq!(env.due(id).await, Some(due_at), "the next match after now");
    assert_eq!(env.pass().await, 0, "nothing more is due");
    assert_eq!(env.after(mark).await.len(), events.len());
    env.finish().await;
}

/// A legacy reminder keeps posting plain text without AI. Once a device
/// approves its upgrade through `/schedule`, the next occurrence on the
/// same timing checks back for that device, quoting the request the
/// reminder was first approved for, not the upgrade request.
#[tokio::test(flavor = "multi_thread")]
async fn a_legacy_reminder_wakes_the_chat_only_once_upgraded() {
    let env = Env::start().await;
    let asked = "Remind me hourly to stretch, I sit too long.";
    let before = env.latest().await;
    assert_eq!(joined(env.send(asked)).await, Ok(()));
    let turn = env.wait_for(before, "ai_started").await.cursor;
    let (id, due_at) = env
        .add_from(
            Some(turn),
            "reminder",
            "Stretch",
            1800,
            "interval",
            Some(3600),
        )
        .await;
    assert_eq!(env.woken(id).await, Some((false, None, env.other)));

    env.advance(id, 1801).await;
    let mark = env.latest().await;
    assert_eq!(env.pass().await, 1);
    let events = env.after(mark).await;
    assert_eq!(kinds(&events), ["reminder"], "{events:?}");
    assert_eq!(reminders(&env, &events), ["Stretch"]);
    assert_eq!(env.fakes.tuning("codex").len(), 1, "no AI ran");
    let next = due_at - 1801 + 3600;
    assert_eq!(env.due(id).await, Some(next));

    let upgrade = "Make my stretch reminder check in with me.";
    env.fakes.plan("codex", TOKEN_A, "tools");
    env.fakes
        .actions(&[format!("/schedule {}", json!({"op": "upgrade", "id": id}))]);
    let mark = env.latest().await;
    let user = env.send(upgrade);
    let requested = env.wait_for(mark, "approval_requested").await;
    assert!(
        requested
            .text
            .starts_with(&format!("/schedule upgrade reminder {id} in this chat.")),
        "{}",
        requested.text
    );
    let decided = env
        .chat
        .decide(env.device, requested.approval_id, true)
        .await;
    assert!(matches!(decided, Ok(None)), "{decided:?}");
    assert_eq!(joined(user).await, Ok(()));
    let answers = env.answers();
    assert_eq!(answers.len(), 1, "{answers:?}");
    assert!(answers[0].0, "upgraded: {answers:?}");
    let upgraded: Value = serde_json::from_str(&answers[0].1).expect("JSON answer");
    assert_eq!(
        (
            &upgraded["id"],
            &upgraded["wake"],
            &upgraded["every_seconds"]
        ),
        (&json!(id), &json!(true), &json!(3600))
    );
    assert_eq!(env.woken(id).await, Some((true, Some(turn), env.device)));
    assert_eq!(env.due(id).await, Some(next), "the same timing");

    env.advance(id, 3600).await;
    env.fakes.plan("codex", TOKEN_A, "reply");
    let mark = env.latest().await;
    assert_eq!(env.pass().await, 1);
    let events = env.after(mark).await;
    woke(&env, &events, env.device, "Stretch");
    assert_eq!(kinds(&events).last(), Some(&"assistant"), "{events:?}");
    let prompt = env.prompt();
    assert!(quotes(&prompt, asked), "{prompt}");
    assert!(!prompt.contains(upgrade), "{prompt}");
    assert_eq!(env.due(id).await, Some(next), "on the original grid");
    env.finish().await;
}
