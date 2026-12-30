//! The page for schedules: `GET /api/schedules` and what a device may do with
//! `POST /api/schedules`. Everything goes over HTTP, and the worker delivers
//! what comes of it. Nested in `schedules.rs` for its [`Env`].

use std::net::{IpAddr, Ipv4Addr};

use croffle_engine::auth::{Auth, Kind};
use croffle_engine::channels::Channels;
use croffle_engine::chat::{self, schedule};
use croffle_engine::db;
use croffle_engine::db::PgPool;
use croffle_proto::v1;
use serde_json::{Value, json};
use tokio::task::JoinHandle;

use super::handoffs::{add_bot, events_in, wait_in};
use super::schedule_archive::{archive, chat_in, place};
use super::{DAY, Env, JSON, joined, kinds};
use crate::fakes::TOKEN_A;
use crate::support::accounts;
use crate::support::{RawResponse, TestDb, request, request_with_body};

const PATH: &str = "/api/schedules";
const ZONE: &str = "Asia/Seoul";
const NEW_YORK: &str = "America/New_York";

fn parsed(response: &RawResponse) -> Value {
    assert_eq!(response.status, 200, "{response:?}");
    serde_json::from_str(&response.body).expect("JSON")
}

/// Every schedule, as the page reads them.
async fn list(env: &Env) -> Vec<Value> {
    let bearer = format!("Authorization: Bearer {}", env.key);
    let mut answer = parsed(&request(env.addr(), "GET", PATH, &[&bearer]).await);
    match answer["schedules"].take() {
        Value::Array(schedules) => schedules,
        other => panic!("a list: {other}"),
    }
}

/// Schedule `id` as listed.
async fn one(env: &Env, id: i64) -> Value {
    let listed = list(env).await;
    let found = listed.into_iter().find(|schedule| schedule["id"] == id);
    found.expect("listed")
}

/// The answer to an accepted change.
async fn ask(env: &Env, body: Value) -> Value {
    parsed(&env.post(PATH, &body).await)
}

async fn refused(env: &Env, body: Value, status: u16) {
    let response = env.post(PATH, &body).await;
    assert_eq!(response.status, status, "{body}: {response:?}");
}

fn id(schedule: &Value) -> i64 {
    schedule["id"].as_i64().expect("schedule ID")
}

fn ids(listed: &[Value]) -> Vec<i64> {
    listed.iter().map(id).collect()
}

async fn runs(env: &Env, id: i64) -> Vec<Value> {
    match ask(env, json!({"op": "runs", "id": id})).await["runs"].take() {
        Value::Array(runs) => runs,
        other => panic!("a list: {other}"),
    }
}

/// The `schedules_changed` events after `after`, each checked to name nothing.
async fn announced(env: &Env, after: i64) -> usize {
    let events: Vec<(i64, i64, i64, String)> = sqlx::query_as(
        "SELECT bot_id, session_id, approval_id, text FROM croffle.events \
         WHERE kind = 'schedules_changed' AND cursor > $1",
    )
    .bind(after)
    .fetch_all(&env.pool)
    .await
    .expect("read events");
    assert!(
        events
            .iter()
            .all(|event| *event == (0, 0, 0, String::new()))
    );
    events.len()
}

/// The wall time `minutes` from now in `zone`, `HH:MM`.
async fn clock(env: &Env, minutes: i32, zone: &str) -> String {
    sqlx::query_scalar(
        "SELECT to_char((now() + make_interval(mins => $1)) AT TIME ZONE $2, 'HH24:MI')",
    )
    .bind(minutes)
    .bind(zone)
    .fetch_one(&env.pool)
    .await
    .expect("read the clock")
}

/// The local date and ISO weekday `days` from now in `zone`.
async fn day(env: &Env, days: i32, zone: &str) -> (String, i32) {
    sqlx::query_as(
        "SELECT to_char(d, 'YYYY-MM-DD'), extract(isodow FROM d)::integer \
         FROM (SELECT (now() AT TIME ZONE $2)::date + $1 AS d) x",
    )
    .bind(days)
    .bind(zone)
    .fetch_one(&env.pool)
    .await
    .expect("read the date")
}

/// The first `time` in `zone` after now on one of the ISO `weekdays`, in Unix
/// milliseconds and as local wall time.
async fn next(env: &Env, time: &str, zone: &str, weekdays: &[i32]) -> (i64, String) {
    sqlx::query_as(
        "SELECT extract(epoch FROM min(x.due))::bigint * 1000, \
             to_char(min(x.due) AT TIME ZONE $2, 'YYYY-MM-DD\"T\"HH24:MI:SS') \
         FROM generate_series(0, 8) n CROSS JOIN LATERAL ( \
             SELECT ((now() AT TIME ZONE $2)::date + n + $1::text::time) AS wall) w \
         CROSS JOIN LATERAL (SELECT w.wall AT TIME ZONE $2 AS due) x \
         WHERE x.due > now() AND extract(isodow FROM w.wall)::integer = ANY ($3)",
    )
    .bind(time)
    .bind(zone)
    .bind(weekdays)
    .fetch_one(&env.pool)
    .await
    .expect("next match")
}

fn create(env: &Env, text: &str, timing: Value) -> Value {
    json!({"op": "create", "bot_id": env.bot, "session_id": env.session, "text": text,
           "timing": timing, "new_chat": false})
}

fn daily(time: &str) -> Value {
    json!({"repeat": "daily", "time": time, "zone": ZONE})
}

/// The approval of schedule `id`: its text, who asked and decided, its turn,
/// and the device the schedule belongs to.
async fn approval(env: &Env, id: i64) -> (String, i64, Option<i64>, Option<i64>, i64) {
    sqlx::query_as(
        "SELECT a.action, a.requested_by, a.decided_by, a.ai_turn, s.device_id \
         FROM croffle.schedules s JOIN croffle.approvals a ON a.id = s.approval_id \
         WHERE s.id = $1 AND a.state = 'approved' AND a.session_id = s.session_id",
    )
    .bind(id)
    .fetch_one(&env.pool)
    .await
    .expect("read approval")
}

/// Runs a pass in the background and waits for the turn it starts in
/// `session`.
async fn started(
    env: &Env,
    session: i64,
) -> (JoinHandle<Result<usize, croffle_engine::Fault>>, i64) {
    let before = env.latest().await;
    let pass = Env::spawn_pass(&env.chat);
    let turn = wait_in(env, session, before, "ai_started").await.cursor;
    (pass, turn)
}

/// Ties a chat that is in no list to a connection called `name`.
async fn channel_chat(env: &Env, name: &str) -> i64 {
    let session: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, title, channel_only) \
         VALUES ($1, false, $2, true) RETURNING id",
    )
    .bind(env.bot)
    .bind(format!("{name} · thread 1"))
    .fetch_one(&env.pool)
    .await
    .expect("add a channel chat");
    sqlx::query(
        "WITH c AS (INSERT INTO croffle.channel_connections \
             (id, sponsor, identity, generation, config) \
             VALUES (repeat('a', 32), $1, '100', repeat('b', 64), \
                 jsonb_build_object('provider', 'discord', 'name', $4::text)) RETURNING id) \
         INSERT INTO croffle.channel_conversations (connection_id, bot_id, key, session_id) \
         SELECT id, $2, 'thread', $3 FROM c",
    )
    .bind(env.device)
    .bind(env.bot)
    .bind(session)
    .bind(name)
    .execute(&env.pool)
    .await
    .expect("connect it");
    session
}

/// The list holds the schedules of every chat, whatever made them, the soonest
/// first and paused ones last. Of a channel it names only the connection.
#[tokio::test(flavor = "multi_thread")]
async fn the_list_covers_every_chat_of_the_account_alone() {
    let mut env = Env::start().await;
    let primary = env.session;
    let (scout, _) = add_bot(&env, "Scout").await;
    let (direct, due) = env
        .add("reminder", "Stretch", 4 * DAY, "interval", Some(259_200))
        .await;
    env.session = channel_chat(&env, "Support · EU").await;
    let (channel, _) = env.add("prompt", "Sum up", 3 * DAY, "daily", None).await;
    env.session = chat_in(&env, "Team", &[env.bot, scout], None).await;
    let group = env.session;
    let mut body = create(&env, "Report", daily("09:00"));
    body["bot_id"] = scout.into();
    body["new_chat"] = true.into();
    let made = ask(&env, body).await;
    let (paused, _) = env.add("prompt", "Later", 60, "once", None).await;
    ask(&env, json!({"op": "pause", "id": paused})).await;

    let listed = list(&env).await;
    assert_eq!(ids(&listed), [id(&made), channel, direct, paused]);
    assert_eq!(listed[0], made);
    let (due_at_ms, at) = next(&env, "09:00", ZONE, &[1, 2, 3, 4, 5, 6, 7]).await;
    assert_eq!(
        made,
        json!({"id": id(&made), "kind": "prompt", "text": "Report", "at": at, "zone": ZONE,
               "repeat": "daily", "every_seconds": null, "wake": true, "new_chat": true,
               "bot_id": scout, "session_id": group, "due_at_ms": due_at_ms, "paused": false,
               "requested": false, "revision": 1, "last_run": null})
    );
    assert_eq!(
        listed[1]["channel"],
        json!({"provider": "discord", "name": "Support · EU"})
    );
    let old = &listed[2];
    assert_eq!(
        (&old["wake"], &old["every_seconds"], &old["session_id"]),
        (&json!(false), &json!(259_200), &json!(primary))
    );
    assert_eq!(old["due_at_ms"], due * 1000);
    // This one has no bot to answer it: it is shown, but never runs.
    assert_eq!(
        (&listed[3]["bot_id"], &listed[3]["paused"]),
        (&json!(env.bot), &json!(true))
    );
    assert!(listed.iter().skip(2).all(|s| s.get("channel").is_none()));

    sqlx::query("DELETE FROM croffle.channel_connections")
        .execute(&env.pool)
        .await
        .expect("remove the connection");
    assert_eq!(
        one(&env, channel).await["channel"],
        json!({"provider": "unknown", "name": "Support · EU"})
    );

    let auth = Auth::new(env.pool.clone());
    let token = auth.issue(Kind::Node).await.expect("issue node token");
    let node = auth
        .redeem(&token, Kind::Node, IpAddr::V4(Ipv4Addr::new(192, 0, 2, 9)))
        .await
        .expect("pair a node");
    let bearer = format!("Authorization: Bearer {}", node.key);
    let run = json!({"op": "run", "id": direct}).to_string();
    let addr = env.addr();
    assert_eq!(request(addr, "GET", PATH, &[&bearer]).await.status, 403);
    let posted = request_with_body(addr, "POST", PATH, &[JSON, &bearer], &run).await;
    assert_eq!(posted.status, 403);
    assert_eq!(request(addr, "GET", PATH, &[]).await.status, 401);
    env.finish().await;
}

#[tokio::test]
async fn another_account_sees_and_changes_nothing() {
    let (harness, _home) = accounts::start().await;
    let owner = accounts::Device::owner(&harness).await;
    let member = owner.invite("bob").await;
    let session = owner.bot("Sketches").await["session_id"].clone();
    let bot = owner.get("/api/bots").await[0]["id"].clone();
    let body = json!({"op": "create", "bot_id": bot, "session_id": session, "text": "Mine",
                      "timing": daily("09:00"), "new_chat": false});
    let made = owner.post(PATH, &body).await;
    assert_eq!(owner.get(PATH).await, json!({"schedules": [made]}));
    assert_eq!(member.get(PATH).await, json!({"schedules": []}));
    for op in ["pause", "run", "cancel", "runs"] {
        let body = json!({"op": op, "id": made["id"]});
        assert_eq!(member.write(PATH, &body).await.status, 400, "{op}");
    }
    assert_eq!(owner.get(PATH).await["schedules"][0], made);
    accounts::finish(harness).await;
}

/// Every rule starts at its first match after now. The approval names what
/// was stored, and the schedule belongs to the device that made it.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_creates_each_kind_of_rule() {
    let env = Env::start().await;
    let (past, soon) = (clock(&env, -2, ZONE).await, clock(&env, 10, ZONE).await);
    let all = [1, 2, 3, 4, 5, 6, 7];
    let (_, today) = day(&env, 0, ZONE).await;
    let cases = [
        (daily(&past), next(&env, &past, ZONE, &all).await),
        (daily(&soon), next(&env, &soon, ZONE, &all).await),
        (
            json!({"repeat": "weekdays", "time": past, "zone": ZONE}),
            next(&env, &past, ZONE, &all[..5]).await,
        ),
        (
            json!({"repeat": "weekly", "weekday": today, "time": past, "zone": ZONE}),
            next(&env, &past, ZONE, &[today]).await,
        ),
        (
            json!({"repeat": "weekly", "weekday": today % 7 + 1, "time": soon, "zone": ZONE}),
            next(&env, &soon, ZONE, &[today % 7 + 1]).await,
        ),
    ];
    let before = env.latest().await;
    let count = cases.len();
    for (timing, (due, at)) in cases {
        let made = ask(&env, create(&env, "Tidy up", timing.clone())).await;
        assert_eq!(
            (&made["due_at_ms"], &made["at"], &made["repeat"]),
            (&json!(due), &json!(at), &timing["repeat"]),
            "{timing}"
        );
    }
    let (date, _) = day(&env, 2, ZONE).await;
    let once = json!({"repeat": "once", "at": format!("{date}T18:30:00"), "zone": ZONE});
    let made = ask(&env, create(&env, "여행 짐 싸기", once)).await;
    assert_eq!(made["at"], format!("{date}T18:30:00"));
    assert_eq!(announced(&env, before).await, count + 1);
    let (text, asked, decided, turn, owner) = approval(&env, id(&made)).await;
    assert_eq!(
        (asked, decided, turn, owner),
        (env.device, Some(env.device), None, env.device)
    );
    assert!(
        text.ends_with(&format!(
            "\nkind: prompt\nnext: {date}T18:30:00\nzone: {ZONE}\nrepeat: once\n\
             text (17 bytes):\n여행 짐 싸기"
        )),
        "{text}"
    );

    // The longest text, every byte escaped, still fits a request.
    let long = "\u{1}".repeat(2048);
    let made = ask(&env, create(&env, &long, daily("09:00"))).await;
    assert_eq!(made["text"], long);

    Auth::new(env.pool.clone())
        .revoke(env.device)
        .await
        .expect("revoke");
    assert_eq!(env.count("croffle.schedules").await, 0);
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_cannot_create_what_could_not_run() {
    let mut env = Env::start().await;
    let (scout, scouts) = add_bot(&env, "Scout").await;
    let fine = create(&env, "Tidy up", daily("09:00"));
    let (yesterday, _) = day(&env, -1, ZONE).await;
    let before = env.latest().await;
    let zone = ZONE;
    for timing in [
        json!({"repeat": "daily", "time": "24:00", "zone": zone}),
        json!({"repeat": "daily", "time": "9:00", "zone": zone}),
        json!({"repeat": "daily", "time": "09:00", "zone": "Mars/Base"}),
        json!({"repeat": "daily", "time": "09:00", "zone": "\u{0}"}),
        json!({"repeat": "daily", "time": "09:00"}),
        json!({"repeat": "daily", "time": "09:00", "zone": zone, "weekday": 1}),
        json!({"repeat": "weekly", "time": "09:00", "zone": zone}),
        json!({"repeat": "weekly", "weekday": 0, "time": "09:00", "zone": zone}),
        json!({"repeat": "weekly", "weekday": 8, "time": "09:00", "zone": zone}),
        json!({"repeat": "once", "at": format!("{yesterday}T09:00:00"), "zone": zone}),
        json!({"repeat": "once", "at": "2999-02-30T09:00:00", "zone": zone}),
        json!({"repeat": "once", "at": "2999-01-01T09:00", "zone": zone}),
        // Skipped when daylight saving begins there.
        json!({"repeat": "once", "at": "2034-03-12T02:30:00", "zone": NEW_YORK}),
        json!({"repeat": "interval", "every_seconds": 60, "zone": zone}),
        json!({"repeat": "cron", "cron": "* * * * *", "zone": zone}),
        json!(["daily", "09:00", zone]),
        json!(null),
    ] {
        refused(&env, create(&env, "Tidy up", timing), 400).await;
    }
    for (field, value) in [
        ("text", json!(" ")),
        ("text", json!("x".repeat(2049))),
        ("text", json!("password: hunter2hunter2")),
        ("text", json!(null)),
        ("new_chat", json!(null)),
        ("bot_id", json!(scout)),
        ("session_id", json!(9_999_999)),
        ("kind", json!("reminder")),
    ] {
        let mut body = fine.clone();
        body[field] = value;
        refused(&env, body, 400).await;
    }
    let mut body = fine.clone();
    body.as_object_mut().expect("object").remove("new_chat");
    refused(&env, body, 400).await;

    // Chats with fewer rights than the app's own.
    let channel = channel_chat(&env, "Support").await;
    let connected = chat_in(&env, "MCP", &[], None).await;
    sqlx::query("UPDATE croffle.sessions SET connected_app = true WHERE id = $1")
        .bind(connected)
        .execute(&env.pool)
        .await
        .expect("mark the chat");
    for session in [channel, connected] {
        let mut body = fine.clone();
        body["session_id"] = session.into();
        refused(&env, body, 403).await;
    }

    assert_eq!(announced(&env, before).await, 0);
    assert_eq!(env.count("croffle.approvals").await, 0);
    for _ in 0..64 {
        env.add("prompt", "Existing", DAY, "once", None).await;
    }
    refused(&env, fine.clone(), 429).await;
    assert_eq!(env.count("croffle.approvals").await, 64);
    env.session = scouts;
    let mut body = create(&env, "Elsewhere", daily("09:00"));
    body["bot_id"] = scout.into();
    ask(&env, body).await;
    env.finish().await;
}

/// A device chooses the member that answers, and only that one does.
#[tokio::test(flavor = "multi_thread")]
async fn the_chosen_member_of_a_group_answers() {
    let mut env = Env::start().await;
    let (scout, _) = add_bot(&env, "Scout").await;
    env.session = chat_in(&env, "Team", &[env.bot, scout], None).await;
    let mut body = create(&env, "Look around", daily("09:00"));
    body["bot_id"] = scout.into();
    let made = id(&ask(&env, body).await);
    // An edit has no turn either and keeps the bot.
    let edit = json!({"op": "update", "id": made, "revision": 1, "text": "Look closely"});
    assert_eq!(ask(&env, edit).await["bot_id"], scout);
    env.advance(made, DAY).await;
    let before = env.latest().await;
    assert_eq!(env.pass().await, 1);
    let events = env.after(before).await;
    assert_eq!(kinds(&events)[..2], ["scheduled", "ai_started"]);
    assert_eq!(events[0].text, "Look closely");
    assert!(events.iter().all(|event| event.bot_id == scout));
    assert!(events.iter().all(|event| event.actor_id == env.device));

    // A bot that is not of the chat answers nothing.
    let (stranger, _) = add_bot(&env, "Stranger").await;
    sqlx::query("UPDATE croffle.schedules SET bot_id = $1")
        .bind(stranger)
        .execute(&env.pool)
        .await
        .expect("change the bot");
    env.advance(made, DAY).await;
    assert_eq!(env.pass().await, 0);
    env.finish().await;
}

/// An edit changes only what it names, under a new approval of the device
/// that made it.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_keeps_the_rest_and_belongs_to_its_device() {
    let env = Env::start().await;
    let (every, every_due) = env.add("prompt", "Check", 90, "interval", Some(300)).await;
    let (cron, _) = env.add("prompt", "Report", 3600, "daily", None).await;
    sqlx::query(
        "UPDATE croffle.schedules SET recurrence = 'cron', cron = '0 9 * * MON', wake = true, \
             local_time = NULL WHERE id = $1",
    )
    .bind(cron)
    .execute(&env.pool)
    .await
    .expect("make it a cron schedule");
    let (cron_due, before) = (env.due(cron).await, env.latest().await);

    let edited = ask(
        &env,
        json!({"op": "update", "id": every, "revision": 1, "text": "Check twice"}),
    )
    .await;
    assert_eq!(edited, one(&env, every).await);
    assert_eq!(
        (
            &edited["text"],
            &edited["every_seconds"],
            &edited["due_at_ms"],
            &edited["revision"]
        ),
        (
            &json!("Check twice"),
            &json!(300),
            &json!(every_due * 1000),
            &json!(2)
        )
    );
    let (text, asked, decided, turn, owner) = approval(&env, every).await;
    assert_eq!(
        (asked, decided, turn, owner),
        (env.device, Some(env.device), None, env.device)
    );
    assert!(
        text.contains(&format!("/schedule update {every}, ")),
        "{text}"
    );
    assert!(
        text.ends_with("\nrepeat: interval every 300 seconds\ntext (11 bytes):\nCheck twice"),
        "{text}"
    );
    let moved = json!({"op": "update", "id": cron, "revision": 1, "new_chat": true});
    let moved = ask(&env, moved).await;
    assert_eq!(
        (&moved["cron"], &moved["new_chat"], &moved["text"]),
        (&json!("0 9 * * MON"), &json!(true), &json!("Report"))
    );
    assert_eq!(env.due(cron).await, cron_due);
    assert!(
        approval(&env, cron)
            .await
            .0
            .contains("\nrepeat: cron 0 9 * * MON\n")
    );
    let back = json!({"op": "update", "id": cron, "revision": 2, "new_chat": false});
    assert_eq!(ask(&env, back).await["new_chat"], false);
    assert!(
        approval(&env, cron)
            .await
            .0
            .contains("in this chat as a scheduled")
    );

    // Another rule takes the place of the old one.
    let time = clock(&env, -2, ZONE).await;
    let (due, _) = next(&env, &time, ZONE, &[1, 2, 3, 4, 5, 6, 7]).await;
    let timed = json!({"op": "update", "id": cron, "revision": 3, "timing": daily(&time)});
    let timed = ask(&env, timed).await;
    assert_eq!(
        (&timed["repeat"], &timed["due_at_ms"], timed.get("cron")),
        (&json!("daily"), &json!(due), None)
    );
    assert_eq!(announced(&env, before).await, 4);

    // Someone who saw an older one changes nothing.
    let approvals = env.count("croffle.approvals").await;
    let stale = json!({"op": "update", "id": cron, "revision": 3, "text": "Lost"});
    refused(&env, stale, 409).await;
    for (field, value) in [
        ("text", json!("")),
        ("text", json!(null)),
        ("kind", json!("reminder")),
        ("bot_id", json!(env.bot)),
        (
            "timing",
            json!({"repeat": "daily", "time": "25:00", "zone": ZONE}),
        ),
    ] {
        let mut body = json!({"op": "update", "id": cron, "revision": 4});
        body[field] = value;
        refused(&env, body, 400).await;
    }
    refused(&env, json!({"op": "update", "id": 999, "revision": 1}), 400).await;
    assert_eq!(one(&env, cron).await, timed);
    assert_eq!(env.count("croffle.approvals").await, approvals);

    // The device that approved it first no longer matters.
    let auth = Auth::new(env.pool.clone());
    auth.revoke(env.other).await.expect("revoke");
    assert_eq!(list(&env).await.len(), 2);
    let before = env.latest().await;
    auth.revoke(env.device).await.expect("revoke");
    assert_eq!(env.count("croffle.schedules").await, 0);
    assert_eq!(announced(&env, before).await, 1);
    env.finish().await;
}

/// Reminders stay what they are: one from before posts its text without AI
/// also after an edit, and none runs in a new chat. An upgrade that was
/// prepared for the text before an edit finds the turn it came from.
#[tokio::test(flavor = "multi_thread")]
async fn an_edited_reminder_stays_a_reminder() {
    let mut env = Env::start().await;
    let turn = v1::Event {
        kind: "ai_started".to_owned(),
        bot_id: env.bot,
        session_id: env.session,
        ..v1::Event::default()
    };
    let turn = env.events.append(env.device, turn).await.expect("turn");
    let (old, _) = env
        .add_from(Some(turn.cursor), "reminder", "Stretch", -1, "daily", None)
        .await;
    let edit = json!({"op": "update", "id": old, "revision": 1, "text": "Stand up"});
    let edited = ask(&env, edit).await;
    assert_eq!(
        (&edited["kind"], &edited["wake"]),
        (&json!("reminder"), &json!(false))
    );
    assert_eq!(
        env.woken(old).await,
        Some((false, Some(turn.cursor), env.device))
    );
    assert!(approval(&env, old).await.0.contains("without AI"));
    for (revision, new_chat, status) in [(2, true, 400), (2, false, 200)] {
        let body = json!({"op": "update", "id": old, "revision": revision, "new_chat": new_chat});
        refused(&env, body, status).await;
    }
    let before = env.latest().await;
    assert_eq!(env.pass().await, 1);
    let events = env.after(before).await;
    assert_eq!(kinds(&events), ["reminder"]);
    assert_eq!(events[0].text, "Stand up");
    let last = &one(&env, old).await["last_run"];
    assert_eq!(
        (&last["outcome"], &last["cursor"], &last["manual"]),
        (&json!("done"), &json!(events[0].cursor), &json!(false))
    );

    env.session = channel_chat(&env, "Support").await;
    let (channel, _) = env.add("prompt", "Sum up", DAY, "daily", None).await;
    let body = json!({"op": "update", "id": channel, "revision": 1, "new_chat": true});
    assert_eq!(ask(&env, body).await["new_chat"], true);
    let body = json!({"op": "update", "id": channel, "revision": 2, "text": "Sum up well"});
    assert_eq!(ask(&env, body).await["text"], "Sum up well");
    env.finish().await;
}

/// A paused schedule does not run. Resuming skips what it missed, and what
/// happens once and has passed stays paused.
#[tokio::test(flavor = "multi_thread")]
async fn pausing_skips_runs_until_resumed() {
    let env = Env::start().await;
    let (daily, due) = env.add("prompt", "Report", -5, "daily", None).await;
    let (cron, _) = env.add("prompt", "Report", -5, "daily", None).await;
    sqlx::query(
        "UPDATE croffle.schedules SET recurrence = 'cron', cron = '* * * * *', wake = true, \
             local_time = NULL WHERE id = $1",
    )
    .bind(cron)
    .execute(&env.pool)
    .await
    .expect("make it a cron schedule");
    let (once, _) = env.add("prompt", "Report", -5, "once", None).await;
    let (later, later_due) = env.add("prompt", "Report", DAY, "once", None).await;
    let before = env.latest().await;
    for schedule in [daily, cron, once, later] {
        for _ in 0..2 {
            let paused = ask(&env, json!({"op": "pause", "id": schedule})).await;
            assert_eq!(
                (&paused["paused"], &paused["revision"]),
                (&json!(true), &json!(1))
            );
        }
    }
    assert_eq!(announced(&env, before).await, 4, "only what changed");
    assert_eq!(env.pass().await, 0);
    assert_eq!(env.due(daily).await, Some(due));

    // The bot learns it too, from its own list.
    let own = json!({"session_id": env.session, "op": "list"});
    let own = ask(&env, own).await;
    let own = own["schedules"].as_array().expect("schedules");
    assert_eq!(own.len(), 4);
    assert!(own.iter().all(|schedule| schedule["paused"] == true));

    let before = env.latest().await;
    let resume = |id: i64| json!({"op": "resume", "id": id});
    let resumed = ask(&env, resume(daily)).await;
    assert_eq!(
        (&resumed["paused"], &resumed["due_at_ms"]),
        (&json!(false), &json!((due + DAY) * 1000))
    );
    ask(&env, resume(cron)).await;
    ask(&env, resume(later)).await;
    assert_eq!(env.due(later).await, Some(later_due));
    refused(&env, resume(once), 409).await;
    assert_eq!(one(&env, once).await["paused"], true);
    assert_eq!(announced(&env, before).await, 3);
    ask(&env, resume(later)).await;
    assert_eq!(announced(&env, before).await, 3);
    let ahead: bool = sqlx::query_scalar(
        "SELECT due_at > now() - interval '5 seconds' \
                            FROM croffle.schedules WHERE id = $1",
    )
    .bind(cron)
    .fetch_one(&env.pool)
    .await
    .expect("read the due time");
    assert!(ahead, "the next minute");

    // What is overdue but not paused is not skipped by resuming it.
    env.advance(daily, 2 * DAY).await;
    ask(&env, resume(daily)).await;
    ask(&env, json!({"op": "pause", "id": cron})).await;
    assert_eq!(env.pass().await, 1);
    env.finish().await;
}

/// A run asked for leaves times and rule alone and happens once, also for a
/// paused schedule and one that happens once.
#[tokio::test(flavor = "multi_thread")]
async fn a_run_by_hand_is_one_extra_run() {
    let env = Env::start().await;
    let (daily, daily_due) = env.add("prompt", "Report", DAY, "daily", None).await;
    let (once, once_due) = env.add("prompt", "Greet", DAY, "once", None).await;
    ask(&env, json!({"op": "pause", "id": once})).await;
    archive(&env, "chat", env.session).await;
    for (schedule, due, text) in [(daily, daily_due, "Report"), (once, once_due, "Greet")] {
        let run = json!({"op": "run", "id": schedule});
        let before = env.latest().await;
        for _ in 0..2 {
            assert_eq!(ask(&env, run.clone()).await["requested"], true);
        }
        assert_eq!(announced(&env, before).await, 1);
        assert_eq!(env.pass().await, 1);
        assert_eq!(env.pass().await, 0, "asked twice, run once");
        assert_eq!(announced(&env, before).await, 2);
        assert_eq!(env.due(schedule).await, Some(due));
        let events = env.after(before).await;
        assert_eq!(
            (events[0].kind.as_str(), events[0].text.as_str()),
            ("scheduled", text)
        );
        let prompt = env.prompt();
        assert!(prompt.contains(schedule::BY_HAND), "{prompt}");
        assert_eq!(
            prompt.contains("repeats until it is cancelled"),
            schedule == daily,
            "{prompt}"
        );
        let listed = one(&env, schedule).await;
        assert_eq!(
            (&listed["requested"], &listed["paused"]),
            (&json!(false), &json!(schedule == once))
        );
        assert_eq!(
            listed["last_run"],
            json!({"id": listed["last_run"]["id"], "at_ms": listed["last_run"]["at_ms"],
                   "session_id": env.session, "cursor": events[0].cursor, "outcome": "done",
                   "manual": true})
        );
    }
    assert_eq!(
        place(&env, env.session).await,
        (false, None),
        "brought back"
    );

    // Due and asked for: once for each, and what happens once goes last.
    ask(&env, json!({"op": "resume", "id": once})).await;
    ask(&env, json!({"op": "run", "id": once})).await;
    env.advance(once, DAY + 5).await;
    assert_eq!(env.pass().await, 1);
    assert!(env.due(once).await.is_some(), "still to come");
    assert_eq!(env.pass().await, 1);
    assert_eq!(env.due(once).await, None);
    assert!(!env.prompt().contains(schedule::BY_HAND));
    assert_eq!(env.pass().await, 0);
    refused(&env, json!({"op": "run", "id": once}), 400).await;
    env.finish().await;
}

/// Runs in new chats do not overlap either, not even after a switch to the
/// home chat. Two engines start a request once.
#[tokio::test(flavor = "multi_thread")]
async fn a_run_by_hand_waits_for_the_last_run() {
    let env = Env::start().await;
    let (id, _) = env.add("prompt", "Report", DAY, "daily", None).await;
    let edit = json!({"op": "update", "id": id, "revision": 1, "new_chat": true});
    ask(&env, edit).await;
    env.fakes.plan("codex", TOKEN_A, "gate");
    ask(&env, json!({"op": "run", "id": id})).await;
    let pass = Env::spawn_pass(&env.chat);
    let run = loop {
        let last = one(&env, id).await["last_run"].take();
        if !last.is_null() {
            break last;
        }
        tokio::time::sleep(super::POLL).await;
    };
    let chat = run["session_id"].as_i64().expect("chat");
    assert_ne!(chat, env.session);
    assert_eq!(run["outcome"], "running");
    wait_in(&env, chat, 0, "ai_started").await;

    // The home chat is free, but the last run still goes on elsewhere.
    ask(&env, json!({"op": "run", "id": id})).await;
    let edit = json!({"op": "update", "id": id, "revision": 2, "new_chat": false});
    assert_eq!(ask(&env, edit).await["requested"], true);
    let channels = Channels::default();
    let second = env.engine();
    for chat in [&env.chat, &second] {
        assert_eq!(schedule::pass(chat, &channels).await, Ok(0));
    }
    env.fakes.plan("codex", TOKEN_A, "reply");
    env.fakes.open_gate();
    assert_eq!(joined(pass).await, Ok(1));
    let before = env.latest().await;
    let (one, two) = tokio::join!(
        schedule::pass(&env.chat, &channels),
        schedule::pass(&second, &channels),
    );
    assert_eq!(one.expect("first pass") + two.expect("second pass"), 1);
    assert_eq!(kinds(&env.after(before).await)[0], "scheduled");
    let sessions: Vec<Value> = runs(&env, id)
        .await
        .iter()
        .map(|r| r["session_id"].clone())
        .collect();
    assert_eq!(sessions, [json!(env.session), json!(chat)]);
    env.finish().await;
}

/// The outcome of a run is that of its turn, as it stands.
#[tokio::test(flavor = "multi_thread")]
async fn runs_tell_how_they_ended() {
    let env = Env::start().await;
    let (id, _) = env.add("prompt", "Clean up", -1, "daily", None).await;
    assert_eq!(runs(&env, id).await, [Value::Null; 0]);
    let run = json!({"op": "run", "id": id});

    assert_eq!(env.pass().await, 1);
    env.fakes.plan("codex", TOKEN_A, "broken");
    ask(&env, run.clone()).await;
    assert_eq!(env.pass().await, 1);

    // It waits for a decision, and is then stopped.
    env.fakes.plan("codex", TOKEN_A, "tools");
    env.fakes.actions(&["/run rm -rf build".to_owned()]);
    ask(&env, run.clone()).await;
    let (pass, turn) = started(&env, env.session).await;
    let asked = env.wait_for(turn, "approval_requested").await;
    assert_eq!(runs(&env, id).await[0]["outcome"], "waiting");
    assert_eq!(one(&env, id).await["last_run"]["outcome"], "waiting");
    let decided = env.chat.decide(env.device, asked.approval_id, false).await;
    assert!(matches!(decided, Ok(None)), "{decided:?}");
    assert_eq!(joined(pass).await, Ok(1));

    env.fakes.plan("codex", TOKEN_A, "gate");
    ask(&env, run.clone()).await;
    let (pass, turn) = started(&env, env.session).await;
    assert_eq!(runs(&env, id).await[0]["outcome"], "running");
    env.chat
        .cancel(env.device, env.session, turn)
        .await
        .expect("stop the run");
    assert_eq!(joined(pass).await, Ok(1));

    // Cut by a restart: failed as soon as nothing holds it any more.
    env.fakes.plan("codex", TOKEN_A, "hang");
    ask(&env, run).await;
    let (pass, _) = started(&env, env.session).await;
    pass.abort();
    let _ = pass.await;
    // The aborted run gives its lease back in the background, maybe already.
    sqlx::query(
        "UPDATE croffle.sessions SET lease_expires = now() WHERE id = $1 AND lease IS NOT NULL",
    )
    .bind(env.session)
    .execute(&env.pool)
    .await
    .expect("let the lease run out");
    let cut = runs(&env, id).await[0].clone();
    assert_eq!(
        (&cut["outcome"], &cut["fault"]),
        (&json!("failed"), &json!("unavailable"))
    );
    chat::recover(&env.pool).await.expect("recover");

    let told: Vec<(String, Option<String>, bool)> = runs(&env, id)
        .await
        .iter()
        .map(|run| {
            (
                run["outcome"].as_str().expect("outcome").to_owned(),
                run.get("fault")
                    .map(|fault| fault.as_str().expect("code").to_owned()),
                run["manual"].as_bool().expect("flag"),
            )
        })
        .collect();
    let row = |outcome: &str, fault: Option<&str>, manual| {
        (outcome.to_owned(), fault.map(str::to_owned), manual)
    };
    let broken = told[3].1.clone();
    assert!(broken.is_some(), "{told:?}");
    assert_eq!(
        told,
        [
            row("failed", Some(chat::INTERRUPTED), true),
            row("stopped", None, true),
            row("done", None, true),
            row("failed", broken.as_deref(), true),
            row("done", None, false),
        ]
    );
    let first = events_in(&env, env.session, 0).await;
    let first = first.iter().find(|event| event.kind == "scheduled");
    assert_eq!(
        runs(&env, id).await[4]["cursor"],
        first.expect("first run").cursor
    );
    env.finish().await;
}

/// The newest 20 runs are kept, and go with the schedule. A chat that is gone
/// does no harm.
#[tokio::test(flavor = "multi_thread")]
async fn runs_are_kept_up_to_twenty() {
    let env = Env::start().await;
    let (note, _) = env.add("reminder", "Stretch", -1, "daily", None).await;
    let mut cursors = Vec::new();
    for _ in 0..22 {
        let before = env.latest().await;
        assert_eq!(env.pass().await, 1);
        cursors.push(json!(env.after(before).await[0].cursor));
        env.advance(note, DAY).await;
    }
    let kept: Vec<Value> = runs(&env, note)
        .await
        .iter()
        .map(|r| r["cursor"].clone())
        .collect();
    cursors.reverse();
    assert_eq!(kept, cursors[..20]);
    assert_eq!(env.count("croffle.schedule_runs").await, 20);

    let (other, _) = env.add("prompt", "Report", DAY, "daily", None).await;
    let edit = json!({"op": "update", "id": other, "revision": 1, "new_chat": true});
    ask(&env, edit).await;
    ask(&env, json!({"op": "run", "id": other})).await;
    ask(&env, json!({"op": "pause", "id": note})).await;
    assert_eq!(env.pass().await, 1);
    let chat = &one(&env, other).await["last_run"]["session_id"];
    sqlx::query("UPDATE croffle.session_records SET deleted_at = now() WHERE id = $1")
        .bind(chat.as_i64())
        .execute(&env.pool)
        .await
        .expect("remove the chat");
    assert_eq!(runs(&env, other).await[0]["outcome"], "done");

    let before = env.latest().await;
    assert_eq!(
        ask(&env, json!({"op": "cancel", "id": other})).await,
        json!({"id": other, "cancelled": true})
    );
    assert_eq!(announced(&env, before).await, 1);
    refused(&env, json!({"op": "cancel", "id": other}), 400).await;
    refused(&env, json!({"op": "runs", "id": other}), 400).await;
    // The form for one chat still reaches only that chat.
    let (_, elsewhere) = add_bot(&env, "Scout").await;
    let mut own = json!({"session_id": elsewhere, "op": "cancel", "id": note});
    refused(&env, own.clone(), 400).await;
    for op in ["pause", "run", "runs", "update"] {
        refused(
            &env,
            json!({"session_id": env.session, "op": op, "id": note}),
            400,
        )
        .await;
    }
    own["session_id"] = env.session.into();
    ask(&env, own).await;
    assert_eq!(env.count("croffle.schedule_runs").await, 0);

    let (last, _) = env.add("prompt", "Report", DAY, "daily", None).await;
    ask(&env, json!({"op": "run", "id": last})).await;
    assert_eq!(env.pass().await, 1);
    let before = env.latest().await;
    env.post("/api/bots/delete", &json!({"bot_id": env.bot}))
        .await
        .assert_json(200, r#"{"ok":true}"#);
    assert_eq!(list(&env).await, [Value::Null; 0]);
    assert_eq!(announced(&env, before).await, 1);
    env.finish().await;
}

/// `croffle.schedule_first` as UTC text.
async fn first(
    pool: &PgPool,
    zone: &str,
    (recurrence, weekday): (&str, Option<i32>),
    time: &str,
    as_of: &str,
) -> String {
    sqlx::query_scalar(
        "SELECT to_char(croffle.schedule_first($1, $2, $3, $4::text::time, $5::text::timestamptz) \
             AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')",
    )
    .bind(zone)
    .bind(recurrence)
    .bind(weekday)
    .bind(time)
    .bind(as_of)
    .fetch_one(pool)
    .await
    .expect("call schedule_first")
}

#[tokio::test]
async fn the_first_match_is_strictly_after_now() {
    let db = TestDb::migrated().await;
    let pool = db.pool().await;
    let (daily, weekdays) = (("daily", None), ("weekdays", None));
    // 2027-01-01 is a Friday.
    for (zone, rule, time, as_of, expected) in [
        (
            "UTC",
            daily,
            "09:00",
            "2027-01-01T08:59:59Z",
            "2027-01-01T09:00:00Z",
        ),
        (
            "UTC",
            daily,
            "09:00",
            "2027-01-01T09:00:00Z",
            "2027-01-02T09:00:00Z",
        ),
        (
            ZONE,
            daily,
            "00:30",
            "2027-01-01T15:00:00Z",
            "2027-01-01T15:30:00Z",
        ),
        (
            "UTC",
            weekdays,
            "09:00",
            "2027-01-01T08:00:00Z",
            "2027-01-01T09:00:00Z",
        ),
        (
            "UTC",
            weekdays,
            "09:00",
            "2027-01-01T10:00:00Z",
            "2027-01-04T09:00:00Z",
        ),
        (
            "UTC",
            ("weekly", Some(5)),
            "09:00",
            "2027-01-01T08:00:00Z",
            "2027-01-01T09:00:00Z",
        ),
        (
            "UTC",
            ("weekly", Some(5)),
            "09:00",
            "2027-01-01T09:00:00Z",
            "2027-01-08T09:00:00Z",
        ),
        (
            "UTC",
            ("weekly", Some(4)),
            "09:00",
            "2027-01-01T08:00:00Z",
            "2027-01-07T09:00:00Z",
        ),
        (
            "UTC",
            ("weekly", Some(7)),
            "09:00",
            "2027-01-01T08:00:00Z",
            "2027-01-03T09:00:00Z",
        ),
        // The clocks skip 02:30 on 14 March 2027, and have 01:30 twice on
        // 7 November 2027.
        (
            NEW_YORK,
            daily,
            "02:30",
            "2027-03-14T05:30:00Z",
            "2027-03-14T07:30:00Z",
        ),
        (
            NEW_YORK,
            daily,
            "02:30",
            "2027-03-14T07:30:00Z",
            "2027-03-15T06:30:00Z",
        ),
        (
            NEW_YORK,
            ("weekly", Some(7)),
            "02:30",
            "2027-03-20T12:00:00Z",
            "2027-03-21T06:30:00Z",
        ),
        (
            NEW_YORK,
            daily,
            "01:30",
            "2027-11-07T04:30:00Z",
            "2027-11-07T06:30:00Z",
        ),
    ] {
        assert_eq!(
            first(&pool, zone, rule, time, as_of).await,
            expected,
            "{rule:?} {time} {zone} after {as_of}"
        );
    }
    pool.close().await;
    db.drop_database().await;
}

/// The bot stored for an earlier schedule is the one that answered it.
#[tokio::test]
async fn earlier_schedules_keep_the_bot_that_answered_them() {
    let db = TestDb::create().await;
    let pool = db.pool().await;
    db::migrator()
        .run_to(143, pool.raw())
        .await
        .expect("migrate to before the page");
    let device: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.devices (kind, key_hash) \
         VALUES ('device', sha256('device'::bytea)) RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("add a device");
    let mut bots = Vec::new();
    for name in ["Lead", "Member", "Guest"] {
        let bot: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.bots (name, created_by) VALUES ($1, $2) RETURNING id",
        )
        .bind(name)
        .bind(device)
        .fetch_one(&pool)
        .await
        .expect("add a bot");
        bots.push(bot);
    }
    let [lead, member, guest] = bots[..] else {
        panic!("three bots");
    };
    let mut chats = Vec::new();
    for members in [vec![], vec![lead, member]] {
        let chat: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.sessions (bot_id, is_primary, members, title) \
             VALUES ($1, false, $2, 'Chat') RETURNING id",
        )
        .bind(lead)
        .bind(members)
        .fetch_one(&pool)
        .await
        .expect("add a chat");
        chats.push(chat);
    }
    let [direct, group] = chats[..] else {
        panic!("two chats");
    };
    // The chat, the chat and bot of the turn that asked, and who answers.
    let cases = [
        (direct, None, Some(lead)),
        (direct, Some((direct, lead)), Some(lead)),
        (direct, Some((direct, guest)), None),
        (group, None, None),
        (group, Some((group, member)), Some(member)),
        (group, Some((group, guest)), None),
        (group, Some((direct, lead)), None),
    ];
    for (chat, turn, _) in cases {
        let turn: Option<i64> = match turn {
            Some((session, bot)) => sqlx::query_scalar(
                "INSERT INTO croffle.events (actor_id, kind, bot_id, session_id, approval_id, text) \
                 VALUES ($1, 'ai_started', $2, $3, 0, '') RETURNING cursor",
            )
            .bind(device)
            .bind(bot)
            .bind(session)
            .fetch_one(&pool)
            .await
            .expect("add a turn"),
            None => None,
        };
        sqlx::query(
            "WITH a AS (INSERT INTO croffle.approvals \
                 (session_id, requested_by, action, ai_turn, state, decided_by, decided_at) \
                 VALUES ($1, $2, '/schedule', $3, 'approved', $2, now()) RETURNING id) \
             INSERT INTO croffle.schedules (session_id, device_id, approval_id, kind, body, \
                 due_at, zone, recurrence) \
             SELECT $1, $2, id, 'prompt', 'Report', now(), 'UTC', 'once' FROM a",
        )
        .bind(chat)
        .bind(device)
        .bind(turn)
        .execute(&pool)
        .await
        .expect("add a schedule");
    }
    db::migrate(&pool).await.expect("upgrade");
    let stored: Vec<(Option<i64>, i64, bool, bool)> = sqlx::query_as(
        "SELECT bot_id, revision, paused, requested_at IS NOT NULL \
         FROM croffle.schedules ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .expect("read schedules");
    let expected = cases.map(|(_, _, bot)| (bot, 1, false, false));
    assert_eq!(stored, expected);
    pool.close().await;
    db.drop_database().await;
}
