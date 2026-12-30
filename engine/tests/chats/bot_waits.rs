//! Paired app snapshots of delegated work. Fixtures store the same durable
//! job transitions as the scheduler; these tests exercise the RPC access,
//! pagination and lifecycle projection, independently of the handoff launcher.

use croffle_engine::auth::Kind;
use croffle_engine::events::Events;
use croffle_proto::v1;
use serde_json::{Value, json};

use crate::fakes::Fakes;
use crate::support::accounts::{self, Device};
use crate::support::mcp::{bearer, pair, parsed};
use crate::support::{self, Harness, RawResponse, TestServer};

const PATH: &str = "/api/bot-waits";
const BRIEF: &str = "private-brief-canary";
const RESULT: &str = "private-result-canary";

struct Env {
    harness: Harness,
    _fakes: Fakes,
    device: i64,
    key: String,
    events: Events,
    source: (i64, i64),
    targets: [(i64, i64); 2],
}

struct Handoff {
    id: i64,
    jobs: Vec<i64>,
    user: i64,
    turn: i64,
}

impl Env {
    async fn start() -> Self {
        let (harness, fakes) = accounts::start().await;
        let (device, key) = pair(&harness, Kind::Device).await;
        let source = bot(&harness, &key, "Sender").await;
        let targets = [
            bot(&harness, &key, "Scout").await,
            bot(&harness, &key, "Scribe").await,
        ];
        let events = Events::new(harness.pool.clone());
        Self {
            harness,
            _fakes: fakes,
            device,
            key,
            events,
            source,
            targets,
        }
    }

    async fn event(&self, chat: (i64, i64), kind: &str, text: &str) -> i64 {
        self.events
            .append(
                self.device,
                v1::Event {
                    kind: kind.to_owned(),
                    bot_id: chat.0,
                    session_id: chat.1,
                    text: text.to_owned(),
                    ..v1::Event::default()
                },
            )
            .await
            .expect("store fixture event")
            .cursor
    }

    async fn add(&self, mode: &str, source: (i64, i64), targets: &[(i64, i64)]) -> Handoff {
        let user = self
            .event(source, "user", "Please delegate this work.")
            .await;
        let turn = self.event(source, "ai_started", &user.to_string()).await;
        self.event(source, "assistant", "I handed the work on.")
            .await;
        let id: i64 = sqlx::query_scalar(
            "WITH a AS (INSERT INTO croffle.approvals \
                 (session_id, requested_by, action, state, decided_by, decided_at, ai_turn) \
                 VALUES ($1, $2, '/bots delegate', 'approved', $2, now(), $3) RETURNING id) \
             INSERT INTO croffle.handoffs \
                 (session_id, bot_id, source_turn, device_id, approval_id, mode) \
             SELECT $1, $4, $3, $2, a.id, $5 FROM a RETURNING id",
        )
        .bind(source.1)
        .bind(self.device)
        .bind(turn)
        .bind(source.0)
        .bind(mode)
        .fetch_one(&self.harness.pool)
        .await
        .expect("store fixture handoff");
        let mut jobs = Vec::new();
        for (position, target) in targets.iter().enumerate() {
            let job = sqlx::query_scalar(
                "INSERT INTO croffle.handoff_jobs (handoff_id, position, bot_id, session_id, brief) \
                 VALUES ($1, $2, $3, $4, $5) RETURNING id",
            ).bind(id).bind((position + 1) as i16).bind(target.0).bind(target.1).bind(BRIEF)
                .fetch_one(&self.harness.pool).await.expect("store fixture job");
            jobs.push(job);
        }
        Handoff {
            id,
            jobs,
            user,
            turn,
        }
    }

    async fn done(&self, work: &Handoff, position: usize, parts: &[&str], truncated: bool) {
        let target = self.targets[position];
        let turn = self.event(target, "ai_started", "").await;
        let (last, earlier) = parts.split_last().expect("at least one reply part");
        for part in earlier {
            self.event(target, "assistant_part", part).await;
        }
        let ended = self.event(target, "assistant", last).await;
        sqlx::query(
            "UPDATE croffle.handoff_jobs SET state = 'done', turn = $2, ended = $3, \
                 ended_at = now(), reply_truncated = $4 WHERE id = $1",
        )
        .bind(work.jobs[position])
        .bind(turn)
        .bind(ended)
        .bind(truncated)
        .execute(&self.harness.pool)
        .await
        .expect("complete reply fixture");
    }

    async fn reported(&self, work: &Handoff) -> i64 {
        let cause = self
            .event(self.source, "report", "Delegated results.")
            .await;
        let report = self
            .event(self.source, "ai_started", &cause.to_string())
            .await;
        self.event(self.source, "assistant", "Reported the results.")
            .await;
        sqlx::query("UPDATE croffle.handoffs SET state = 'done', report_turn = $2 WHERE id = $1")
            .bind(work.id)
            .bind(report)
            .execute(&self.harness.pool)
            .await
            .expect("report fixture");
        report
    }

    async fn read_reply(&self, key: &str, job: i64, query: &str) -> RawResponse {
        support::request(
            self.harness.addr(),
            "GET",
            &format!("{PATH}/{job}/reply?{query}"),
            &[&bearer(key)],
        )
        .await
    }

    async fn get(&self, query: &str) -> Value {
        parsed(&self.read(&self.key, query).await, 200)
    }

    async fn read(&self, key: &str, query: &str) -> RawResponse {
        support::request(
            self.harness.addr(),
            "GET",
            &format!("{PATH}?{query}"),
            &[&bearer(key)],
        )
        .await
    }

    async fn listing(&self) -> Value {
        self.get(&format!("session_id={}", self.source.1)).await
    }

    async fn write(&self, path: &str, body: Value) -> RawResponse {
        support::request_with_body(
            self.harness.addr(),
            "POST",
            path,
            &["Content-Type: application/json", &bearer(&self.key)],
            &body.to_string(),
        )
        .await
    }

    async fn post(&self, path: &str, body: Value) -> Value {
        parsed(&self.write(path, body).await, 200)
    }

    async fn finish(self) {
        accounts::finish(self.harness).await;
    }
}

async fn bot(harness: &Harness, key: &str, name: &str) -> (i64, i64) {
    let session = support::create_bot(harness.addr(), key, name).await;
    let id = sqlx::query_scalar("SELECT bot_id FROM croffle.sessions WHERE id = $1")
        .bind(session)
        .fetch_one(&harness.pool)
        .await
        .expect("read bot");
    (id, session)
}

#[tokio::test]
async fn bot_wait_replies_page_utf8_full_results_with_exact_target_identity() {
    let env = Env::start().await;
    let work = env.add("delegate", env.source, &env.targets).await;
    let first = "가나다🙂".repeat(700);
    let middle = "가나다🙂".repeat(700);
    let last = format!("{}끝", "가나다🙂".repeat(400));
    let full = format!("{first}{middle}{last}");
    env.done(&work, 0, &[&first, &middle, &last], true).await;
    env.done(&work, 1, &["The other target's result."], false)
        .await;
    env.reported(&work).await;
    let waits = env.listing().await;
    assert_eq!(waits["waits"][0]["reply_truncated"], true);
    assert_eq!(waits["waits"][1]["reply_truncated"], false);
    assert!(!waits.to_string().contains("가나다"));

    let (_, reader) = pair(&env.harness, Kind::Device).await;
    let mut offset = 0;
    let mut rebuilt = String::new();
    loop {
        let page = parsed(
            &env.read_reply(
                &reader,
                work.jobs[0],
                &format!("session_id={}&offset={offset}", env.source.1),
            )
            .await,
            200,
        );
        assert_eq!(page["job_id"], work.jobs[0]);
        assert_eq!(page["target_bot_id"], env.targets[0].0);
        assert_eq!(page["target_bot_name"], "Scout");
        assert_eq!(page["offset"], offset);
        let text = page["text"].as_str().expect("reply text");
        assert!(text.len() <= 12 * 1024);
        assert_eq!(text, &full[offset..offset + text.len()]);
        rebuilt.push_str(text);
        let Some(next) = page["next"].as_u64() else {
            break;
        };
        let next = next as usize;
        assert_eq!(next, offset + text.len());
        assert!(next > offset && full.is_char_boundary(next));
        offset = next;
    }
    assert_eq!(rebuilt, full);
    let other = parsed(
        &env.read_reply(
            &reader,
            work.jobs[1],
            &format!("session_id={}", env.source.1),
        )
        .await,
        200,
    );
    assert_eq!(other["target_bot_name"], "Scribe");
    assert_eq!(other["text"], "The other target's result.");
    assert!(other["next"].is_null());
    for offset in [1, full.len() + 1] {
        env.read_reply(
            &reader,
            work.jobs[0],
            &format!("session_id={}&offset={offset}", env.source.1),
        )
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);
    }
    let end = parsed(
        &env.read_reply(
            &reader,
            work.jobs[0],
            &format!("session_id={}&offset={}", env.source.1, full.len()),
        )
        .await,
        200,
    );
    assert_eq!(end["text"], "");
    assert!(end["next"].is_null());
    env.finish().await;
}

#[tokio::test]
async fn bot_wait_replies_require_reported_done_delegation_and_paired_sender_access() {
    let env = Env::start().await;
    let work = env.add("delegate", env.source, &env.targets[..1]).await;
    let query = format!("session_id={}", env.source.1);
    env.read_reply(&env.key, work.jobs[0], &query)
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);
    env.done(&work, 0, &[RESULT], false).await;
    env.read_reply(&env.key, work.jobs[0], &query)
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);
    let report = env.reported(&work).await;
    assert_eq!(
        env.read_reply(&env.key, work.jobs[0], &query).await.status,
        200
    );
    env.read_reply(
        &env.key,
        work.jobs[0],
        &format!("session_id={}", env.targets[0].1),
    )
    .await
    .assert_json(400, r#"{"error":"invalid"}"#);
    env.read_reply(&env.key, i64::MAX, &query)
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);
    for invalid in [
        "".to_owned(),
        format!("{query}&offset=-1"),
        format!("{query}&offset=1&offset=2"),
        format!("{query}&unknown=1"),
    ] {
        env.read_reply(&env.key, work.jobs[0], &invalid)
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
    }
    let endpoint = format!("{PATH}/{}/reply?{query}", work.jobs[0]);
    assert_eq!(
        support::request(env.harness.addr(), "GET", &endpoint, &[])
            .await
            .status,
        401
    );
    let (_, node) = pair(&env.harness, Kind::Node).await;
    assert_eq!(
        env.read_reply(&node, work.jobs[0], &query).await.status,
        403
    );
    assert_eq!(
        env.read_reply(&"0".repeat(64), work.jobs[0], &query)
            .await
            .status,
        401
    );
    assert_eq!(
        support::request(
            env.harness.addr(),
            "GET",
            &endpoint,
            &[&bearer(&env.key), "Origin: https://foreign.example.com"]
        )
        .await
        .status,
        403
    );
    assert_eq!(
        support::raw_request(env.harness.addr(), "POST", &endpoint, &[&bearer(&env.key)])
            .await
            .status,
        404
    );
    let owner = Device::authenticated(env.harness.addr(), env.device, env.key.clone()).await;
    let member = owner.invite("reply_reader").await;
    let own = member.bot("Other sender").await["session_id"]
        .as_i64()
        .expect("member chat");
    member
        .read(&format!("{PATH}/{}/reply?session_id={own}", work.jobs[0]))
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);

    // A different visible turn cannot stand in for the handoff's exact
    // report, nor may a pointer to a non-ai_started event grant access.
    let foreign_turn = env.event(env.targets[1], "ai_started", "").await;
    let not_a_turn = env
        .event(env.source, "assistant", "Not a report turn.")
        .await;
    for invalid_report in [foreign_turn, not_a_turn] {
        sqlx::query("UPDATE croffle.handoffs SET report_turn = $2 WHERE id = $1")
            .bind(work.id)
            .bind(invalid_report)
            .execute(&env.harness.pool)
            .await
            .expect("invalid report fixture");
        env.read_reply(&env.key, work.jobs[0], &query)
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
    }
    sqlx::query("UPDATE croffle.handoffs SET report_turn = $2 WHERE id = $1")
        .bind(work.id)
        .bind(report)
        .execute(&env.harness.pool)
        .await
        .expect("restore report");
    for state in ["failed", "cancelled"] {
        sqlx::query("UPDATE croffle.handoff_jobs SET state = $2 WHERE id = $1")
            .bind(work.jobs[0])
            .bind(state)
            .execute(&env.harness.pool)
            .await
            .expect("non-successful job");
        env.read_reply(&env.key, work.jobs[0], &query)
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
    }
    sqlx::query("UPDATE croffle.handoff_jobs SET state = 'done' WHERE id = $1")
        .bind(work.jobs[0])
        .execute(&env.harness.pool)
        .await
        .expect("restore successful job");
    let channel: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, channel_only) \
         VALUES ($1, false, true) RETURNING id",
    )
    .bind(env.source.0)
    .fetch_one(&env.harness.pool)
    .await
    .expect("channel-only source");
    let channel_source = (env.source.0, channel);
    let channel_work = env.add("delegate", channel_source, &env.targets[..1]).await;
    env.done(&channel_work, 0, &[RESULT], false).await;
    let channel_report = env.event(channel_source, "ai_started", "").await;
    env.event(channel_source, "assistant", "Reported the results.")
        .await;
    sqlx::query("UPDATE croffle.handoffs SET state = 'done', report_turn = $2 WHERE id = $1")
        .bind(channel_work.id)
        .bind(channel_report)
        .execute(&env.harness.pool)
        .await
        .expect("reported channel-only work");
    env.read_reply(
        &env.key,
        channel_work.jobs[0],
        &format!("session_id={channel}"),
    )
    .await
    .assert_json(400, r#"{"error":"invalid"}"#);
    let send = env.add("send", env.source, &env.targets[..1]).await;
    env.done(&send, 0, &["One-way response."], false).await;
    env.read_reply(&env.key, send.jobs[0], &query)
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);

    let (reader_id, reader) = pair(&env.harness, Kind::Device).await;
    let (_, survivor) = pair(&env.harness, Kind::Device).await;
    env.post(&format!("/api/devices/{reader_id}/revoke"), json!({}))
        .await;
    assert_eq!(
        env.read_reply(&reader, work.jobs[0], &query).await.status,
        401
    );
    assert_eq!(
        env.read_reply(&survivor, work.jobs[0], &query).await.status,
        200
    );
    let revoked = env
        .write(&format!("/api/devices/{}/revoke", env.device), json!({}))
        .await;
    assert_eq!(revoked.status, 200);
    assert!(revoked.body.is_empty());
    assert_eq!(
        env.read_reply(&env.key, work.jobs[0], &query).await.status,
        401
    );
    env.read_reply(&survivor, work.jobs[0], &query)
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);
    env.finish().await;
}

#[tokio::test]
async fn bot_wait_replies_follow_exact_source_and_report_rewind_visibility() {
    let env = Env::start().await;
    let work = env.add("delegate", env.source, &env.targets[..1]).await;
    env.done(&work, 0, &[RESULT], false).await;
    let later_user = env
        .event(env.source, "user", "An intervening message.")
        .await;
    env.reported(&work).await;
    let query = format!("session_id={}", env.source.1);
    assert_eq!(
        env.read_reply(&env.key, work.jobs[0], &query).await.status,
        200
    );
    let seen = env.events.latest().await.expect("latest");
    let rewind = env
        .post(
            "/api/chat/rewind",
            json!({"session_id":env.source.1,"cursor":later_user,"seen":seen}),
        )
        .await;
    assert_eq!(env.listing().await["waits"][0]["source_rewound"], false);
    env.read_reply(&env.key, work.jobs[0], &query)
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);
    env.post(
        "/api/chat/rewind/undo",
        json!({"session_id":env.source.1,"id":rewind["id"]}),
    )
    .await;
    assert_eq!(
        env.read_reply(&env.key, work.jobs[0], &query).await.status,
        200
    );

    let seen = env.events.latest().await.expect("latest");
    let rewind = env
        .post(
            "/api/chat/rewind",
            json!({"session_id":env.source.1,"cursor":work.user,"seen":seen}),
        )
        .await;
    assert_eq!(env.listing().await["waits"][0]["source_rewound"], true);
    env.read_reply(&env.key, work.jobs[0], &query)
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);
    env.post(
        "/api/chat/rewind/undo",
        json!({"session_id":env.source.1,"id":rewind["id"]}),
    )
    .await;
    assert_eq!(
        env.read_reply(&env.key, work.jobs[0], &query).await.status,
        200
    );
    env.post("/api/bots/delete", json!({"bot_id":env.targets[0].0}))
        .await;
    let retired = parsed(&env.read_reply(&env.key, work.jobs[0], &query).await, 200);
    assert_eq!(retired["target_bot_id"], env.targets[0].0);
    assert!(retired["target_bot_name"].is_null());
    assert_eq!(retired["text"], RESULT);
    env.finish().await;
}

#[tokio::test]
async fn bot_waits_require_an_active_device_and_exact_account_sender_chat() {
    let env = Env::start().await;
    env.add("delegate", env.source, &env.targets).await;
    let query = format!("session_id={}", env.source.1);
    let (peer_id, peer) = pair(&env.harness, Kind::Device).await;
    let (_, node) = pair(&env.harness, Kind::Node).await;
    assert_eq!(env.read(&peer, &query).await.status, 200);
    assert_eq!(env.read(&node, &query).await.status, 403);
    assert_eq!(env.read(&"0".repeat(64), &query).await.status, 401);
    assert_eq!(
        support::request(env.harness.addr(), "GET", PATH, &[])
            .await
            .status,
        401
    );
    assert_eq!(
        support::request(
            env.harness.addr(),
            "GET",
            &format!("{PATH}?{query}"),
            &[&bearer(&peer), "Origin: https://foreign.example.com"]
        )
        .await
        .status,
        403
    );
    assert_eq!(
        support::raw_request(env.harness.addr(), "POST", PATH, &[&bearer(&peer)])
            .await
            .status,
        404
    );

    for query in [
        "".to_owned(),
        "session_id=0".to_owned(),
        "session_id=9223372036854775807".to_owned(),
        format!("{query}&limit=101"),
        format!("{query}&before=1:5"),
        format!("{query}&session_id=1"),
    ] {
        env.read(&peer, &query)
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
    }
    // A paired device of another account sees no data even when its own
    // numeric chat IDs happen to collide with this account's IDs.
    let owner = Device::authenticated(env.harness.addr(), env.device, env.key.clone()).await;
    let member = owner.invite("wait_reader").await;
    let foreign = member
        .read(&format!("{PATH}?session_id={}", env.source.1))
        .await;
    assert_eq!(foreign.status, 400);
    let own = member.bot("Other account").await["session_id"]
        .as_i64()
        .expect("own chat");
    let own = member.get(&format!("{PATH}?session_id={own}")).await;
    assert_eq!(own["waits"], json!([]));
    foreign.assert_json(400, r#"{"error":"invalid"}"#);

    let channel: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, channel_only) \
         VALUES ($1, false, true) RETURNING id",
    )
    .bind(env.source.0)
    .fetch_one(&env.harness.pool)
    .await
    .expect("channel fixture");
    env.read(&peer, &format!("session_id={channel}"))
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);
    // Revocation of the reader is checked on every request, not cached.
    env.post(&format!("/api/devices/{peer_id}/revoke"), json!({}))
        .await;
    assert_eq!(env.read(&peer, &query).await.status, 401);
    env.finish().await;
}

#[tokio::test]
async fn bot_waits_page_multiple_targets_without_sends_or_other_chat_payloads() {
    let env = Env::start().await;
    let old = env.add("delegate", env.source, &env.targets).await;
    let new = env.add("delegate", env.source, &env.targets).await;
    env.add("send", env.source, &env.targets[..1]).await;
    env.add("delegate", env.targets[0], &env.targets[1..]).await;
    let first = env
        .get(&format!("session_id={}&limit=1", env.source.1))
        .await;
    assert_eq!(first["waits"][0]["handoff_id"], new.id);
    assert_eq!(first["waits"][0]["job_id"], new.jobs[0]);
    assert_eq!(first["waits"][0]["source_bot_name"], "Sender");
    assert_eq!(first["waits"][0]["target_bot_name"], "Scout");
    assert_eq!(first["waits"][0]["target_session_id"], env.targets[0].1);
    assert_eq!(first["next_before"], format!("{}:1", new.id));
    // A new handoff between page requests neither duplicates nor hides any
    // of the older jobs selected by the exclusive keyset.
    env.add("delegate", env.source, &env.targets[..1]).await;
    let second = env
        .get(&format!(
            "session_id={}&limit=2&before={}",
            env.source.1,
            first["next_before"].as_str().expect("next page")
        ))
        .await;
    assert_eq!(second["waits"][0]["job_id"], new.jobs[1]);
    assert_eq!(second["waits"][1]["job_id"], old.jobs[0]);
    let third = env
        .get(&format!(
            "session_id={}&limit=2&before={}",
            env.source.1,
            second["next_before"].as_str().expect("last page")
        ))
        .await;
    assert_eq!(
        third["waits"]
            .as_array()
            .expect("waits")
            .iter()
            .map(|job| job["job_id"].clone())
            .collect::<Vec<_>>(),
        vec![json!(old.jobs[1])]
    );
    assert!(third["next_before"].is_null());
    for page in [&first, &second, &third] {
        let text = page.to_string();
        assert!(!text.contains(BRIEF), "brief must never be app wait data");
        for job in page["waits"].as_array().expect("jobs") {
            assert!(job.get("brief").is_none() && job.get("result").is_none());
        }
    }
    // Another freshly constructed router reads exactly the durable data.
    let snapshot = env.listing().await;
    let reconnected = TestServer::start(env.harness.pool.clone()).await;
    let response = support::request(
        reconnected.addr(),
        "GET",
        &format!("{PATH}?session_id={}", env.source.1),
        &[&bearer(&env.key)],
    )
    .await;
    assert_eq!(parsed(&response, 200), snapshot);
    reconnected.stop().await;
    env.finish().await;
}

#[tokio::test]
async fn bot_waits_project_pending_running_nested_and_each_terminal_outcome() {
    let env = Env::start().await;
    let work = env.add("delegate", env.source, &env.targets).await;
    let waiting = env.listing().await;
    assert_eq!(waiting["waits"][0]["state"], "waiting");
    assert_eq!(waiting["waits"][0]["phase"], "pending");
    let turn = env.event(env.targets[0], "ai_started", "").await;
    sqlx::query("UPDATE croffle.handoff_jobs SET state = 'running', turn = $2 WHERE id = $1")
        .bind(work.jobs[0])
        .bind(turn)
        .execute(&env.harness.pool)
        .await
        .expect("start job");
    assert_eq!(env.listing().await["waits"][0]["phase"], "running");
    let ended = env.event(env.targets[0], "assistant", RESULT).await;
    sqlx::query("UPDATE croffle.handoff_jobs SET state = 'waiting', ended = $2 WHERE id = $1")
        .bind(work.jobs[0])
        .bind(ended)
        .execute(&env.harness.pool)
        .await
        .expect("nested wait");
    let nested = env.listing().await;
    assert_eq!(nested["waits"][0]["state"], "waiting");
    assert_eq!(nested["waits"][0]["phase"], "waiting");
    assert!(nested["waits"][0]["ended_at_ms"].is_null());
    for state in ["done", "failed", "cancelled"] {
        sqlx::query(
            "UPDATE croffle.handoff_jobs SET state = $2, ended_at = now(), \
                     fault = CASE WHEN $2 = 'failed' THEN 'unavailable' END WHERE id = $1",
        )
        .bind(work.jobs[0])
        .bind(state)
        .execute(&env.harness.pool)
        .await
        .expect("end job");
        let listing = env.listing().await;
        assert_eq!(listing["waits"][0]["state"], state);
        assert_eq!(listing["waits"][0]["phase"], state);
        assert!(listing["waits"][0]["ended_at_ms"].as_i64().is_some());
        assert!(!listing.to_string().contains(RESULT));
        assert!(listing["waits"][0].get("fault").is_none());
    }
    // Cancel stops unstarted jobs but not a turn that already runs. Its
    // handoff is cancelled while the job still genuinely waits for its end.
    let turn = env.event(env.targets[1], "ai_started", "").await;
    sqlx::query("UPDATE croffle.handoff_jobs SET state = 'running', turn = $2 WHERE id = $1")
        .bind(work.jobs[1])
        .bind(turn)
        .execute(&env.harness.pool)
        .await
        .expect("running job");
    sqlx::query("UPDATE croffle.handoffs SET state = 'cancelled' WHERE id = $1")
        .bind(work.id)
        .execute(&env.harness.pool)
        .await
        .expect("cancel handoff");
    let listing = env.listing().await;
    assert_eq!(listing["waits"][1]["state"], "waiting");
    assert_eq!(listing["waits"][1]["handoff_state"], "cancelled");
    let pending = env.add("delegate", env.source, &env.targets[..1]).await;
    sqlx::query(
        "UPDATE croffle.handoff_jobs SET state = 'cancelled', ended_at = now() WHERE id = $1",
    )
    .bind(pending.jobs[0])
    .execute(&env.harness.pool)
    .await
    .expect("cancel pending job");
    sqlx::query("UPDATE croffle.handoffs SET state = 'cancelled' WHERE id = $1")
        .bind(pending.id)
        .execute(&env.harness.pool)
        .await
        .expect("cancel pending handoff");
    assert_eq!(env.listing().await["waits"][0]["state"], "cancelled");
    let (_, peer) = pair(&env.harness, Kind::Device).await;
    let revoked = env
        .write(&format!("/api/devices/{}/revoke", env.device), json!({}))
        .await;
    assert_eq!(revoked.status, 200);
    assert!(revoked.body.is_empty());
    assert_eq!(
        env.read(&env.key, &format!("session_id={}", env.source.1))
            .await
            .status,
        401
    );
    let remaining = parsed(
        &env.read(&peer, &format!("session_id={}", env.source.1))
            .await,
        200,
    );
    assert_eq!(remaining["waits"], json!([]));
    env.finish().await;
}

#[tokio::test]
async fn bot_waits_survive_hidden_rewind_undo_and_target_retirement() {
    let env = Env::start().await;
    let work = env.add("delegate", env.source, &env.targets[..1]).await;
    env.post(
        "/api/chat/tree",
        json!({"op":"hide", "id":env.source.1, "hidden":true}),
    )
    .await;
    env.post(
        "/api/chat/tree",
        json!({"op":"hide", "id":env.targets[0].1, "hidden":true}),
    )
    .await;
    let hidden = env.listing().await;
    assert_eq!(hidden["hidden"], true);
    assert_eq!(hidden["waits"][0]["target_hidden"], true);
    assert_eq!(hidden["waits"][0]["source_turn"], work.turn);
    assert_eq!(hidden["waits"][0]["source_rewound"], false);
    let seen = env.events.latest().await.expect("latest");
    let rewind = env
        .post(
            "/api/chat/rewind",
            json!({"session_id":env.source.1, "cursor":work.user, "seen":seen}),
        )
        .await;
    let rewound = env.listing().await;
    assert_eq!(rewound["waits"][0]["job_id"], work.jobs[0]);
    assert_eq!(rewound["waits"][0]["source_rewound"], true);
    env.post(
        "/api/chat/rewind/undo",
        json!({"session_id":env.source.1, "id":rewind["id"]}),
    )
    .await;
    assert_eq!(env.listing().await["waits"][0]["source_rewound"], false);
    env.post("/api/bots/delete", json!({"bot_id":env.targets[0].0}))
        .await;
    let retired = env.listing().await;
    assert_eq!(retired["waits"][0]["state"], "cancelled");
    assert_eq!(retired["waits"][0]["target_bot_id"], env.targets[0].0);
    assert_eq!(retired["waits"][0]["target_session_id"], env.targets[0].1);
    assert!(retired["waits"][0]["target_bot_name"].is_null());
    assert!(retired["waits"][0]["target_hidden"].is_null());
    // A guest can delegate in a chat it does not own. Retiring that guest
    // cancels its work but does not retire the sender chat or erase its jobs.
    let guest = bot(&env.harness, &env.key, "Guest sender").await;
    let guest_work = env
        .add("delegate", (guest.0, env.source.1), &env.targets[1..])
        .await;
    env.post("/api/bots/delete", json!({"bot_id":guest.0}))
        .await;
    let retired_guest = env.listing().await;
    assert_eq!(retired_guest["waits"][0]["job_id"], guest_work.jobs[0]);
    assert_eq!(retired_guest["waits"][0]["state"], "cancelled");
    assert_eq!(retired_guest["waits"][0]["source_bot_id"], guest.0);
    assert!(retired_guest["waits"][0]["source_bot_name"].is_null());
    env.post("/api/bots/delete", json!({"bot_id":env.source.0}))
        .await;
    env.read(&env.key, &format!("session_id={}", env.source.1))
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);
    env.finish().await;
}
