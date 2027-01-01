//! `/schedule` calls of an AI turn and the devices' `POST /api/schedules`:
//! a schedule exists only as a device approved its exact kind, text, time,
//! zone, and rule; a denial, an ended turn, a time already past at the
//! approval, and malformed or foreign requests store
//! nothing and cancel nothing. Active schedules are listed soonest first,
//! at most 64 per chat, and leave with their approving device. A device
//! may list and cancel them without the AI, and a cancelled one never
//! fires. In auto mode the requesting device's call stands for the
//! approval, with the same binding and no pending request. A new reminder
//! wakes its chat's AI when due and remembers the turn that asked for it;
//! a legacy reminder, stored before reminders woke the AI, stays plain
//! text until a device approves its upgrade, which keeps its timing and
//! rule and changes nothing on a denial or a race. A bot's saved approval
//! policy decides its next creation over the fallback and releases no
//! waiting one. An automatic turn does all of it too, but only so many steps
//! and items after the user's message. A cron schedule is bound to its exact expression and zone
//! and starts at the first match after the approval. Nested in [`super`]
//! for its [`Setup`].

use super::*;
use crate::support::{RawResponse, begun, blocked, chained, request_with_body, spent};

const JSON: &str = "Content-Type: application/json";
/// Multi-line text that tries to fake a rule line of the approval.
const TEXT: &str = "물 마시기\nrepeat: daily";
/// Postgres format of a local `at`.
const LOCAL: &str = "YYYY-MM-DD\"T\"HH24:MI:SS";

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

    /// The chat of a second bot with its own running turn for `device`.
    async fn second(setup: &Setup) -> Self {
        let (bot, session): (i64, i64) = sqlx::query_as(
            "WITH bot AS (INSERT INTO croffle.bots (name, created_by) \
             VALUES ('second', $1) RETURNING id) \
             INSERT INTO croffle.sessions (bot_id) SELECT id FROM bot \
             RETURNING bot_id, id",
        )
        .bind(setup.device.id)
        .fetch_one(setup.pool())
        .await
        .expect("add chat");
        Self::running(setup, bot, session).await
    }

    /// A running turn of `bot` in `session` for `device`.
    async fn running(setup: &Setup, bot: i64, session: i64) -> Self {
        let turn = appended(setup, bot, session, "ai_started", "").await;
        sqlx::query(
            "UPDATE croffle.sessions SET ai_turn = $2, \
             lease = nextval('croffle.session_leases'), \
             lease_expires = now() + interval '1 hour' WHERE id = $1",
        )
        .bind(session)
        .bind(turn)
        .execute(setup.pool())
        .await
        .expect("lease session");
        Self { bot, session, turn }
    }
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

fn call(request: &Value) -> String {
    format!("/schedule {request}")
}

fn parsed(outcome: Result<String, Fault>) -> Result<Value, Fault> {
    outcome.map(|text| serde_json::from_str(&text).expect("JSON schedule answer"))
}

/// Runs one `/schedule` call of the main turn that asks nothing.
async fn schedule(setup: &Setup, request: Value) -> Result<Value, Fault> {
    parsed(setup.execute(&call(&request)).await)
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

/// Creates `request` in `thread` as approved by `decider`; answers the
/// schedule's ID and the approval.
async fn approved(setup: &Setup, thread: Thread, request: &Value, decider: i64) -> (i64, i64) {
    let (task, approval) = asking(setup, thread, request).await;
    assert_eq!(setup.chat.decide(decider, approval, true).await, Ok(None));
    let created = parsed(finished(task).await).expect("created");
    (created["id"].as_i64().expect("schedule ID"), approval)
}

fn reminder(text: &str, after: i64) -> Value {
    json!({"op": "create", "kind": "reminder", "text": text, "after_seconds": after})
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

/// Session, approving device, approval, kind, body, zone, recurrence,
/// every_seconds, and the due time as wall time in its zone.
type Row = (
    i64,
    i64,
    i64,
    String,
    String,
    String,
    String,
    Option<i32>,
    String,
);

async fn stored(setup: &Setup, id: i64) -> Option<Row> {
    sqlx::query_as(
        "SELECT session_id, device_id, approval_id, kind, body, zone, recurrence, \
                every_seconds, to_char(due_at AT TIME ZONE zone, $2) \
         FROM croffle.schedules WHERE id = $1",
    )
    .bind(id)
    .bind(LOCAL)
    .fetch_optional(setup.pool())
    .await
    .expect("read schedule")
}

/// Whether schedule `id` wakes the AI, and the turn whose request it
/// remembers.
async fn woken(setup: &Setup, id: i64) -> Option<(bool, Option<i64>)> {
    sqlx::query_as("SELECT wake, original_turn FROM croffle.schedules WHERE id = $1")
        .bind(id)
        .fetch_optional(setup.pool())
        .await
        .expect("read schedule")
}

/// A schedule of the main chat as stored before reminders woke the AI:
/// no `wake` or `original_turn` given, approved by `sponsor` in `turn`
/// when that is known. Due `offset` seconds from now, to the second,
/// once or every `every` seconds.
async fn legacy(
    setup: &Setup,
    sponsor: i64,
    turn: Option<i64>,
    kind: &str,
    body: &str,
    offset: i64,
    every: Option<i32>,
) -> i64 {
    sqlx::query_scalar(
        "WITH a AS (INSERT INTO croffle.approvals \
             (session_id, requested_by, action, ai_turn, state, decided_by, decided_at) \
         VALUES ($1, $2, 'fixture', $3, 'approved', $2, now()) RETURNING id) \
         INSERT INTO croffle.schedules \
             (session_id, device_id, approval_id, kind, body, due_at, zone, recurrence, \
              every_seconds) \
         SELECT $1, $2, a.id, $4, $5, \
             date_trunc('second', now()) + make_interval(secs => $6), 'UTC', \
             CASE WHEN $7::int IS NULL THEN 'once' ELSE 'interval' END, $7 \
         FROM a RETURNING id",
    )
    .bind(setup.session)
    .bind(sponsor)
    .bind(turn)
    .bind(kind)
    .bind(body)
    .bind(offset as f64)
    .bind(every)
    .fetch_one(setup.pool())
    .await
    .expect("store legacy schedule")
}

/// The approving device and approval of schedule `id`.
async fn sponsor(setup: &Setup, id: i64) -> Option<(i64, i64)> {
    sqlx::query_as("SELECT device_id, approval_id FROM croffle.schedules WHERE id = $1")
        .bind(id)
        .fetch_optional(setup.pool())
        .await
        .expect("read schedule")
}

fn upgrade(id: i64) -> Value {
    json!({"op": "upgrade", "id": id})
}

async fn schedules(setup: &Setup) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM croffle.schedules")
        .fetch_one(setup.pool())
        .await
        .expect("count schedules")
}

async fn approvals(setup: &Setup) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM croffle.approvals")
        .fetch_one(setup.pool())
        .await
        .expect("count approvals")
}

/// Wall time in `zone` at `offset` (a Postgres interval) after today's
/// midnight there, as `at` takes it.
async fn day(setup: &Setup, zone: &str, offset: &str) -> String {
    sqlx::query_scalar(
        "SELECT to_char(date_trunc('day', now() AT TIME ZONE $1) + $2::interval, $3)",
    )
    .bind(zone)
    .bind(offset)
    .bind(LOCAL)
    .fetch_one(setup.pool())
    .await
    .expect("local day")
}

/// Wall time in `zone` `offset` from now, to the second.
async fn from_now(setup: &Setup, zone: &str, offset: &str) -> String {
    sqlx::query_scalar("SELECT to_char((now() AT TIME ZONE $1) + $2::interval, $3)")
        .bind(zone)
        .bind(offset)
        .bind(LOCAL)
        .fetch_one(setup.pool())
        .await
        .expect("local time")
}

/// 09:00 in `zone` on the first day after today with ISO weekday `iso`
/// (1 Monday to 7 Sunday).
async fn next_weekday(setup: &Setup, zone: &str, iso: i32) -> String {
    sqlx::query_scalar(
        "SELECT to_char(d + ((($2 - extract(isodow FROM d)::int) + 7) % 7) * interval '1 day' \
                + interval '9 hours', $3) \
         FROM (SELECT date_trunc('day', now() AT TIME ZONE $1) + interval '1 day' AS d) t",
    )
    .bind(zone)
    .bind(iso)
    .bind(LOCAL)
    .fetch_one(setup.pool())
    .await
    .expect("next weekday")
}

/// Seconds between a `now` answer and the database's clock in its zone.
async fn skew(setup: &Setup, now: &Value) -> f64 {
    sqlx::query_scalar(
        "SELECT abs(extract(epoch FROM $1::timestamp - (now() AT TIME ZONE $2)))::float8",
    )
    .bind(now["now"].as_str().expect("now"))
    .bind(now["zone"].as_str().expect("zone"))
    .fetch_one(setup.pool())
    .await
    .expect("compare clocks")
}

/// 09:00 on the first Monday, Wednesday, or Friday in `zone` strictly
/// after `approval` was decided.
async fn next_mwf(setup: &Setup, approval: i64, zone: &str) -> String {
    sqlx::query_scalar(
        "SELECT to_char(min(d.wall), $3) \
         FROM (SELECT decided_at AT TIME ZONE $2 AS decided \
               FROM croffle.approvals WHERE id = $1) a \
         CROSS JOIN LATERAL (SELECT date_trunc('day', a.decided) + n * interval '1 day' \
                                    + interval '9 hours' AS wall \
                             FROM generate_series(0, 7) n) d \
         WHERE d.wall > a.decided AND extract(isodow FROM d.wall) IN (1, 3, 5)",
    )
    .bind(approval)
    .bind(zone)
    .bind(LOCAL)
    .fetch_one(setup.pool())
    .await
    .expect("next Monday, Wednesday, or Friday")
}

/// Asserts that approval text `text` shows each of `parts`.
fn shows(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "{part:?} in {text}");
    }
}

fn ids(listed: &Value) -> Vec<i64> {
    listed["schedules"]
        .as_array()
        .expect("schedules")
        .iter()
        .map(|schedule| schedule["id"].as_i64().expect("schedule ID"))
        .collect()
}

async fn post(setup: &Setup, key: Option<&str>, body: &Value) -> RawResponse {
    let bearer = key.map(|key| format!("Authorization: Bearer {key}"));
    let mut headers = vec![JSON];
    headers.extend(bearer.as_deref());
    request_with_body(
        setup.harness.addr(),
        "POST",
        "/api/schedules",
        &headers,
        &body.to_string(),
    )
    .await
}

fn body(response: &RawResponse) -> Value {
    assert_eq!(response.status, 200, "{response:?}");
    serde_json::from_str(&response.body).expect("JSON schedules answer")
}

#[tokio::test]
async fn schedules_hold_exactly_what_was_approved() {
    let setup = Setup::start().await;
    let (device, other) = (setup.device.id, setup.other.id);
    let main = Thread::main(&setup);

    // The clock answers local wall time, UTC unless a zone is named.
    let now = schedule(&setup, json!({"op": "now"})).await.expect("now");
    assert_eq!(now["zone"], "UTC");
    assert!(skew(&setup, &now).await < 5.0, "{now}");
    let seoul = schedule(&setup, json!({"op": "now", "zone": "Asia/Seoul"}))
        .await
        .expect("now in Seoul");
    assert_eq!(seoul["zone"], "Asia/Seoul");
    assert!(skew(&setup, &seoul).await < 5.0, "{seoul}");

    // The user sees the exact schedule; a denial stores nothing.
    let at = day(&setup, "Asia/Seoul", "2 days 09:00").await;
    let request = json!({"op": "create", "kind": "reminder", "text": TEXT,
                         "at": at, "zone": "Asia/Seoul"});
    let (task, denied) = asking(&setup, main, &request).await;
    let text = requested(&setup, denied).await;
    shows(
        &text,
        &[
            "\nkind: reminder\n",
            &format!("\nat: {at}\n"),
            "\nzone: Asia/Seoul\n",
            "\nrepeat: once\n",
        ],
    );
    assert!(
        text.ends_with(&format!("\ntext ({} bytes):\n{TEXT}", TEXT.len())),
        "the whole text comes last: {text}"
    );
    assert_eq!(setup.chat.decide(other, denied, false).await, Ok(None));
    assert_eq!(parsed(finished(task).await), Err(Fault::Forbidden));
    assert_eq!(schedules(&setup).await, 0);
    assert_eq!(
        of(&setup, denied).await,
        [
            entry("approval_requested", denied, device, &text),
            entry("approval_denied", denied, other, ""),
        ]
    );

    // Approved, it is stored as shown for the approving device.
    let (task, approval) = asking(&setup, main, &request).await;
    assert_eq!(requested(&setup, approval).await, text);
    assert_eq!(setup.chat.decide(other, approval, true).await, Ok(None));
    let created = parsed(finished(task).await).expect("created");
    let id = created["id"].as_i64().expect("schedule ID");
    assert_eq!(
        created,
        json!({"id": id, "kind": "reminder", "text": TEXT, "at": at, "zone": "Asia/Seoul",
               "repeat": "once", "every_seconds": null, "wake": true, "new_chat": false})
    );
    assert_eq!(
        woken(&setup, id).await,
        Some((true, Some(setup.turn))),
        "a new reminder wakes the AI and remembers the turn that asked"
    );
    assert_eq!(
        stored(&setup, id).await,
        Some((
            setup.session,
            other,
            approval,
            "reminder".to_owned(),
            TEXT.to_owned(),
            "Asia/Seoul".to_owned(),
            "once".to_owned(),
            None,
            at.clone(),
        ))
    );
    assert_eq!(
        of(&setup, approval).await[1..],
        [
            entry("approval_approved", approval, other, ""),
            entry("result", approval, other, &format!("schedule {id} created")),
        ]
    );

    // A relative reminder counts from the approval, in UTC.
    let request = reminder("stretch", 3600);
    let (task, relative) = asking(&setup, main, &request).await;
    shows(
        &requested(&setup, relative).await,
        &[
            "\nafter: 3600 seconds from approval\n",
            "\nzone: UTC\n",
            "\nrepeat: once\n",
            "\ntext (7 bytes):\nstretch",
        ],
    );
    assert_eq!(setup.chat.decide(device, relative, true).await, Ok(None));
    let created = parsed(finished(task).await).expect("created");
    let later = created["id"].as_i64().expect("schedule ID");
    assert_eq!(
        (&created["kind"], &created["zone"], &created["repeat"]),
        (&json!("reminder"), &json!("UTC"), &json!("once"))
    );
    let due: bool = sqlx::query_scalar(
        "SELECT due_at > now() + interval '3500 seconds' \
            AND due_at <= now() + interval '3601 seconds' \
            AND to_char(due_at AT TIME ZONE 'UTC', $3) = $2 \
         FROM croffle.schedules WHERE id = $1",
    )
    .bind(later)
    .bind(created["at"].as_str().expect("at"))
    .bind(LOCAL)
    .fetch_one(setup.pool())
    .await
    .expect("read due time");
    assert!(due, "{created}");

    // Recurring schedules keep their rule, down to the shortest interval.
    let start = day(&setup, "America/New_York", "1 day 07:30").await;
    let request = json!({"op": "create", "kind": "prompt", "text": "Summarize the build failures.",
                         "at": start, "zone": "America/New_York",
                         "repeat": "interval", "every_seconds": 60});
    let (task, every) = asking(&setup, main, &request).await;
    shows(
        &requested(&setup, every).await,
        &[
            "\nkind: prompt\n",
            &format!("\nat: {start}\n"),
            "\nzone: America/New_York\n",
            "\nrepeat: interval every 60 seconds\n",
        ],
    );
    assert_eq!(setup.chat.decide(device, every, true).await, Ok(None));
    let created = parsed(finished(task).await).expect("created");
    let interval = created["id"].as_i64().expect("schedule ID");
    assert_eq!(
        created,
        json!({"id": interval, "kind": "prompt", "text": "Summarize the build failures.",
               "at": start, "zone": "America/New_York", "repeat": "interval",
               "every_seconds": 60, "wake": true, "new_chat": false})
    );
    assert_eq!(woken(&setup, interval).await, Some((true, None)));
    assert_eq!(
        stored(&setup, interval)
            .await
            .map(|row| (row.2, row.6, row.7)),
        Some((every, "interval".to_owned(), Some(60)))
    );
    let request = json!({"op": "create", "kind": "reminder", "text": "Check the build.",
                         "at": start, "zone": "America/New_York",
                         "repeat": "interval", "every_seconds": 60});
    let (minutely, _) = approved(&setup, main, &request, device).await;
    assert_eq!(
        stored(&setup, minutely)
            .await
            .map(|row| (row.3, row.6, row.7)),
        Some(("reminder".to_owned(), "interval".to_owned(), Some(60)))
    );

    let monday = next_weekday(&setup, "Europe/Berlin", 1).await;
    let request = json!({"op": "create", "kind": "prompt", "text": "Plan the week.",
                         "at": monday, "zone": "Europe/Berlin", "repeat": "weekdays"});
    let (weekdays, _) = approved(&setup, main, &request, device).await;
    assert_eq!(
        stored(&setup, weekdays)
            .await
            .map(|row| (row.6, row.7, row.8)),
        Some(("weekdays".to_owned(), None, monday.clone()))
    );
    let listed = schedule(&setup, json!({"op": "list"})).await.expect("list");
    let mut expected = ids(&listed);
    expected.sort_unstable();
    let mut created = vec![id, later, interval, minutely, weekdays];
    created.sort_unstable();
    assert_eq!(expected, created);
    setup.harness.finish().await;
}

/// A cron schedule is approved by its exact expression and zone, and is
/// first due at the first match after the approval, not after the request.
/// Devices list and cancel it like any other.
#[tokio::test]
async fn cron_schedules_start_at_the_first_match_after_approval() {
    let setup = Setup::start().await;
    let (device, other) = (setup.device.id, setup.other.id);
    let main = Thread::main(&setup);
    let request = json!({"op": "create", "kind": "reminder", "text": TEXT, "repeat": "cron",
                         "cron": "0 9 * * MON,WED,FRI", "zone": "Asia/Seoul"});
    let (task, approval) = asking(&setup, main, &request).await;
    let text = requested(&setup, approval).await;
    shows(
        &text,
        &[
            "\nkind: reminder\n",
            "\nzone: Asia/Seoul\n",
            "\nrepeat: cron 0 9 * * MON,WED,FRI\n",
        ],
    );
    assert!(
        text.ends_with(&format!("\ntext ({} bytes):\n{TEXT}", TEXT.len())),
        "the whole text comes last: {text}"
    );
    assert_eq!(schedules(&setup).await, 0);
    // Decided four days on, past the first match after the request.
    sqlx::query(
        "UPDATE croffle.approvals SET state = 'approved', decided_by = $2, \
         decided_at = now() + interval '4 days' WHERE id = $1",
    )
    .bind(approval)
    .bind(other)
    .execute(setup.pool())
    .await
    .expect("decide later");
    setup.events.notify();
    let created = parsed(finished(task).await).expect("created");
    let id = created["id"].as_i64().expect("schedule ID");
    let at = next_mwf(&setup, approval, "Asia/Seoul").await;
    assert_eq!(
        created,
        json!({"id": id, "kind": "reminder", "text": TEXT, "at": at, "zone": "Asia/Seoul",
               "repeat": "cron", "cron": "0 9 * * MON,WED,FRI", "every_seconds": null,
               "wake": true, "new_chat": false})
    );
    assert_eq!(sponsor(&setup, id).await, Some((other, approval)));
    assert_eq!(woken(&setup, id).await, Some((true, Some(setup.turn))));

    // Every third day stays an exact interval, without a cron field.
    let request = json!({"op": "create", "kind": "reminder", "text": "water",
                         "after_seconds": 60, "repeat": "interval", "every_seconds": 259_200});
    let (interval, _) = approved(&setup, main, &request, device).await;
    let listed = schedule(&setup, json!({"op": "list"})).await.expect("list");
    assert_eq!(ids(&listed), [interval, id]);
    assert_eq!(listed["schedules"][0]["every_seconds"], 259_200);
    assert_eq!(listed["schedules"][0].get("cron"), None);
    assert_eq!(listed["schedules"][1], created);

    let key = setup.other.key.as_str();
    let request = json!({"session_id": setup.session, "op": "list"});
    assert_eq!(body(&post(&setup, Some(key), &request).await), listed);
    let request = json!({"session_id": setup.session, "op": "cancel", "id": id});
    assert_eq!(
        body(&post(&setup, Some(key), &request).await),
        json!({"id": id, "cancelled": true})
    );
    assert_eq!(stored(&setup, id).await, None);
    setup.harness.finish().await;
}

/// In auto mode a cron prompt is stored at once, in UTC unless a zone is
/// given, with an approved row that names its expression.
#[tokio::test]
async fn auto_mode_stores_cron_prompts_at_once() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let device = setup.device.id;
    let request = |cron: &str| {
        json!({"op": "create", "kind": "prompt", "text": "Report the costs.",
               "repeat": "cron", "cron": cron})
    };
    let created = schedule(&setup, request("0 9 * * 1,3,5"))
        .await
        .expect("created");
    let id = created["id"].as_i64().expect("schedule ID");
    let (sponsored, approval) = sponsor(&setup, id).await.expect("stored");
    assert_eq!(sponsored, device);
    let at = next_mwf(&setup, approval, "UTC").await;
    assert_eq!(
        created,
        json!({"id": id, "kind": "prompt", "text": "Report the costs.", "at": at, "zone": "UTC",
               "repeat": "cron", "cron": "0 9 * * 1,3,5", "every_seconds": null, "wake": true,
               "new_chat": false})
    );
    shows(
        &requested(&setup, approval).await,
        &["\nzone: UTC\n", "\nrepeat: cron 0 9 * * 1,3,5\n"],
    );
    assert_eq!(
        setup.approval(approval).await,
        ("approved".to_owned(), Some(device))
    );

    // An expression that never matches stores nothing, not even an approval.
    assert_eq!(
        schedule(&setup, request("0 0 30 2 *")).await,
        Err(Fault::Invalid)
    );
    assert_eq!(
        (approvals(&setup).await, schedules(&setup).await),
        (1, 1),
        "only the first"
    );
    assert!(
        setup
            .log()
            .await
            .iter()
            .all(|(kind, ..)| !kind.starts_with("approval_")),
        "nothing asked"
    );
    setup.harness.finish().await;
}

/// A cron request of another shape, or whose expression is malformed or
/// never matches, is refused before anyone is asked.
#[tokio::test]
async fn invalid_cron_requests_ask_nothing() {
    let setup = Setup::start().await;
    let main = Thread::main(&setup);
    let at = day(&setup, "UTC", "2 days 09:00").await;
    let create = |extra: Value| {
        let mut request = json!({"op": "create", "kind": "reminder", "text": "x"});
        request
            .as_object_mut()
            .expect("object")
            .extend(extra.as_object().expect("object").clone());
        request
    };
    let mut requests = vec![
        create(json!({"repeat": "cron"})),
        create(json!({"repeat": "cron", "after_seconds": 60})),
        create(json!({"repeat": "cron", "cron": 5})),
        create(json!({"repeat": "cron", "cron": "0 9 * * *", "at": at})),
        create(json!({"repeat": "cron", "cron": "0 9 * * *", "after_seconds": 60})),
        create(json!({"repeat": "cron", "cron": "0 9 * * *", "every_seconds": 60})),
        create(json!({"repeat": "cron", "cron": "0 9 * * *", "zone": "Mars/Olympus"})),
        create(json!({"cron": "0 9 * * *"})),
        create(json!({"cron": "0 9 * * *", "after_seconds": 60})),
        create(json!({"repeat": "daily", "cron": "0 9 * * *", "at": at})),
        create(
            json!({"repeat": "interval", "cron": "0 9 * * *", "after_seconds": 60,
                      "every_seconds": 60}),
        ),
    ];
    // Every minute, spelled out in more than 128 bytes.
    let minutes: Vec<String> = (0..60).map(|minute| minute.to_string()).collect();
    let long = format!("{} * * * *", minutes.join(","));
    for cron in [
        "",
        "@daily",
        "0 9 * *",
        "0 0 9 * * *",
        "0 9 * * * 2030",
        "0 9 * * *\n",
        "0\t9 * * *",
        "0 9 * * * rm -rf build",
        "60 9 * * *",
        "0 24 * * *",
        "0 9 * * 월",
        "0 0 30 2 *",
        "0 0 31 4,6 *",
        &long,
    ] {
        requests.push(create(json!({"repeat": "cron", "cron": cron})));
    }
    for request in requests {
        assert_eq!(
            unasked(&setup, main, &request).await,
            Err(Fault::Invalid),
            "{request}"
        );
    }
    assert_eq!((approvals(&setup).await, schedules(&setup).await), (0, 0));
    setup.harness.finish().await;
}

#[tokio::test]
async fn ended_turns_past_times_and_revoked_sponsors_keep_nothing() {
    let setup = Setup::start().await;
    let (device, other) = (setup.device.id, setup.other.id);
    let main = Thread::main(&setup);

    // A turn that ends while the approval waits stores nothing.
    let (task, expired) = asking(&setup, main, &reminder("stretch", 600)).await;
    setup.update(setup.turn, true, HOUR).await;
    assert_eq!(parsed(finished(task).await), Err(Fault::Conflict));
    setup.expire(setup.turn).await;
    assert_eq!(setup.approval(expired).await.0, "denied");
    assert_eq!(schedules(&setup).await, 0);
    setup.update(setup.turn, false, HOUR).await;

    // A turn that no longer runs asks nothing and changes nothing.
    let (kept, _) = approved(&setup, main, &reminder("kept", 600), device).await;
    let asked = approvals(&setup).await;
    let stale = Thread {
        turn: setup.turn + 1000,
        ..main
    };
    for request in [
        reminder("stale", 600),
        json!({"op": "list"}),
        json!({"op": "cancel", "id": kept}),
    ] {
        assert_eq!(
            unasked(&setup, stale, &request).await,
            Err(Fault::Conflict),
            "{request}"
        );
    }
    setup.update(setup.turn, false, -1.0).await;
    assert_eq!(
        unasked(&setup, main, &reminder("lapsed", 600)).await,
        Err(Fault::Conflict),
        "an expired lease"
    );
    setup.update(setup.turn, false, HOUR).await;
    assert_eq!(approvals(&setup).await, asked);
    assert!(stored(&setup, kept).await.is_some());

    // A time already past is refused, also when it passed by the approval.
    let past = from_now(&setup, "UTC", "-1 hour").await;
    assert_eq!(
        unasked(
            &setup,
            main,
            &json!({"op": "create", "kind": "reminder", "text": "late", "at": past}),
        )
        .await,
        Err(Fault::Invalid)
    );
    assert_eq!(approvals(&setup).await, asked);
    let soon = from_now(&setup, "UTC", "1 hour").await;
    let request = json!({"op": "create", "kind": "reminder", "text": "soon", "at": soon});
    let (task, late) = asking(&setup, main, &request).await;
    // Decided a day later, as if the user approved it after the time.
    sqlx::query(
        "UPDATE croffle.approvals SET state = 'approved', decided_by = $2, \
         decided_at = now() + interval '1 day' WHERE id = $1",
    )
    .bind(late)
    .bind(device)
    .execute(setup.pool())
    .await
    .expect("decide late");
    setup.events.notify();
    assert_eq!(parsed(finished(task).await), Err(Fault::Invalid));
    assert_eq!(
        of(&setup, late).await.last(),
        Some(&entry("error", late, device, "invalid"))
    );
    assert_eq!(schedules(&setup).await, 1);

    // Revoking the approving device cancels only its schedules.
    let (theirs, _) = approved(&setup, main, &reminder("theirs", 900), other).await;
    let listed = schedule(&setup, json!({"op": "list"})).await.expect("list");
    assert_eq!(ids(&listed), [kept, theirs]);
    Auth::new(setup.pool().clone())
        .revoke(other)
        .await
        .expect("revoke the approving device");
    assert_eq!(stored(&setup, theirs).await, None);
    let listed = schedule(&setup, json!({"op": "list"})).await.expect("list");
    assert_eq!(ids(&listed), [kept]);
    setup.harness.finish().await;
}

#[tokio::test]
async fn schedules_page_soonest_first_up_to_the_cap() {
    let setup = Setup::start().await;
    let device = setup.device.id;
    let main = Thread::main(&setup);

    // 62 stored ones due in two hours and later, then two created ones due
    // sooner, the later one soonest.
    sqlx::query(
        "WITH a AS (INSERT INTO croffle.approvals \
             (session_id, requested_by, action, state, decided_by, decided_at) \
         SELECT $1, $2, 'fixture ' || g, 'approved', $2, now() \
         FROM generate_series(1, 62) g RETURNING id) \
         INSERT INTO croffle.schedules \
             (session_id, device_id, approval_id, kind, body, due_at, zone, recurrence) \
         SELECT $1, $2, id, 'reminder', 'fixture', \
             now() + make_interval(secs => (7200 + id * 60)::float8), 'UTC', 'once' \
         FROM a",
    )
    .bind(setup.session)
    .bind(device)
    .execute(setup.pool())
    .await
    .expect("store fixtures");
    let fixtures: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM croffle.schedules WHERE session_id = $1 ORDER BY due_at, id",
    )
    .bind(setup.session)
    .fetch_all(setup.pool())
    .await
    .expect("read fixture order");
    let (r0, _) = approved(&setup, main, &reminder("r0", 600), device).await;
    let (r1, _) = approved(&setup, main, &reminder("r1", 300), device).await;
    let soonest: Vec<i64> = [r1, r0].into_iter().chain(fixtures).collect();

    let first = schedule(&setup, json!({"op": "list"})).await.expect("list");
    assert_eq!(ids(&first), soonest[..10]);
    assert_eq!(first["next"], 10);
    assert_eq!(
        first["schedules"][0],
        json!({"id": soonest[0], "kind": "reminder", "text": "r1",
               "at": first["schedules"][0]["at"], "zone": "UTC", "repeat": "once",
               "every_seconds": null, "wake": true, "new_chat": false})
    );
    let (mut listed, mut ats) = (Vec::new(), Vec::new());
    let mut next = json!(0);
    while let Some(offset) = next.as_i64() {
        let page = schedule(&setup, json!({"op": "list", "offset": offset}))
            .await
            .expect("list page");
        listed.extend(ids(&page));
        ats.extend(
            page["schedules"]
                .as_array()
                .expect("schedules")
                .iter()
                .map(|schedule| schedule["at"].as_str().expect("at").to_owned()),
        );
        next = page["next"].clone();
    }
    assert_eq!(listed, soonest);
    assert!(ats.is_sorted(), "{ats:?}");
    let last = schedule(&setup, json!({"op": "list", "limit": 3, "offset": 62}))
        .await
        .expect("last page");
    assert_eq!(ids(&last), soonest[62..]);
    assert_eq!(last["next"], Value::Null);
    assert_eq!(
        last["schedules"][0]["wake"], false,
        "a reminder stored before waking ones stays plain"
    );

    // The 65th asks nothing.
    let asked = approvals(&setup).await;
    assert_eq!(
        unasked(&setup, main, &reminder("one too many", 600)).await,
        Err(Fault::Limited)
    );
    assert_eq!(approvals(&setup).await, asked);

    // A cancellation asks nothing and frees a place.
    let cancelled = schedule(&setup, json!({"op": "cancel", "id": soonest[5]}))
        .await
        .expect("cancel");
    assert_eq!(cancelled, json!({"id": soonest[5], "cancelled": true}));
    assert_eq!(approvals(&setup).await, asked);
    assert_eq!(stored(&setup, soonest[5]).await, None);
    assert_eq!(
        schedule(&setup, json!({"op": "cancel", "id": soonest[5]})).await,
        Err(Fault::Invalid)
    );
    let page = schedule(&setup, json!({"op": "list", "limit": 2, "offset": 4}))
        .await
        .expect("list");
    assert_eq!(ids(&page), [soonest[4], soonest[6]]);
    assert_eq!(page["next"], 6);
    let (replaced, _) = approved(&setup, main, &reminder("replaced", 60), device).await;
    let first = schedule(&setup, json!({"op": "list", "limit": 1}))
        .await
        .expect("list");
    assert_eq!(ids(&first), [replaced]);
    assert_eq!(schedules(&setup).await, 64);
    setup.harness.finish().await;
}

#[tokio::test]
async fn foreign_and_malformed_requests_change_nothing() {
    let setup = Setup::start().await;
    let device = setup.device.id;
    let main = Thread::main(&setup);

    // Another chat's schedule is neither listed nor cancelled here.
    let second = Thread::second(&setup).await;
    let (foreign, _) = approved(&setup, second, &reminder("elsewhere", 600), device).await;
    let listed = schedule(&setup, json!({"op": "list"})).await.expect("list");
    assert_eq!(listed, json!({"schedules": [], "next": null}));
    for id in [foreign, foreign + 1000] {
        assert_eq!(
            schedule(&setup, json!({"op": "cancel", "id": id})).await,
            Err(Fault::Invalid),
            "{id}"
        );
    }
    assert!(stored(&setup, foreign).await.is_some());
    let theirs = parsed(finished(spawn_in(&setup, second, &json!({"op": "list"}))).await)
        .expect("list there");
    assert_eq!(ids(&theirs), [foreign]);

    // Only a legacy reminder of this chat is upgraded.
    let plain = legacy(&setup, device, None, "reminder", "plain", 600, None).await;
    let prompt = legacy(&setup, device, None, "prompt", "Report.", 600, None).await;
    let (waking, _) = approved(&setup, main, &reminder("awake", 600), device).await;

    let (asked, kept) = (approvals(&setup).await, schedules(&setup).await);
    let at = day(&setup, "Asia/Seoul", "2 days 09:00").await;
    let saturday = next_weekday(&setup, "Asia/Seoul", 6).await;
    let create = |extra: Value| {
        let mut request = json!({"op": "create", "kind": "reminder", "text": "x"});
        request
            .as_object_mut()
            .expect("object")
            .extend(extra.as_object().expect("object").clone());
        request
    };
    for request in [
        json!({"op": "now", "zone": "Mars/Olympus"}),
        json!({"op": "now", "zone": "+09:00"}),
        json!({"op": "now", "verbose": true}),
        json!({"op": "update", "id": foreign}),
        json!({"kind": "reminder", "text": "x", "after_seconds": 60}),
        json!({"op": "create", "kind": "alarm", "text": "x", "after_seconds": 60}),
        json!({"op": "create", "text": "x", "after_seconds": 60}),
        json!({"op": "create", "kind": "reminder", "after_seconds": 60}),
        json!({"op": "create", "kind": "reminder", "text": "", "after_seconds": 60}),
        json!({"op": "create", "kind": "reminder", "text": "  \n", "after_seconds": 60}),
        json!({"op": "create", "kind": "reminder", "text": "x".repeat(2049), "after_seconds": 60}),
        json!({"op": "create", "kind": "reminder", "text": "가".repeat(683), "after_seconds": 60}),
        create(json!({})),
        create(json!({"at": at, "after_seconds": 60})),
        create(json!({"at": format!("{at}+09:00"), "zone": "Asia/Seoul"})),
        create(json!({"at": format!("{at}Z")})),
        create(json!({"at": at.replace('T', " ")})),
        create(json!({"at": &at[..16]})),
        create(json!({"at": "2030-02-30T09:00:00"})),
        create(json!({"at": at, "zone": "Mars/Olympus"})),
        create(json!({"after_seconds": 0})),
        create(json!({"after_seconds": -5})),
        create(json!({"after_seconds": 31_536_001})),
        create(json!({"after_seconds": 1.5})),
        create(json!({"after_seconds": "60"})),
        create(json!({"after_seconds": 60, "repeat": "monthly"})),
        create(json!({"at": at, "zone": "Asia/Seoul", "repeat": "interval"})),
        create(json!({"at": at, "zone": "Asia/Seoul", "repeat": "interval", "every_seconds": 59})),
        json!({"op": "create", "kind": "prompt", "text": "x", "after_seconds": 60,
               "repeat": "interval", "every_seconds": 59}),
        create(
            json!({"at": at, "zone": "Asia/Seoul", "repeat": "interval", "every_seconds": 31_536_001}),
        ),
        create(json!({"at": at, "zone": "Asia/Seoul", "repeat": "daily", "every_seconds": 900})),
        create(json!({"at": at, "zone": "Asia/Seoul", "every_seconds": 900})),
        create(json!({"at": saturday, "zone": "Asia/Seoul", "repeat": "weekdays"})),
        create(json!({"after_seconds": 60, "approved": true})),
        create(json!({"after_seconds": 60, "new_chat": true})),
        json!({"op": "create", "kind": "prompt", "text": "x", "after_seconds": 60,
               "new_chat": "true"}),
        json!({"op": "list", "limit": 0}),
        json!({"op": "list", "limit": 11}),
        json!({"op": "list", "offset": -1}),
        json!({"op": "list", "session": second.session}),
        json!({"op": "list", "session_id": second.session}),
        json!({"op": "list", "bot_id": setup.bot}),
        json!({"op": "cancel"}),
        json!({"op": "cancel", "id": foreign.to_string()}),
        json!({"op": "cancel", "id": foreign, "session_id": second.session}),
        json!({"op": "upgrade"}),
        json!({"op": "upgrade", "id": plain.to_string()}),
        json!({"op": "upgrade", "id": plain, "after_seconds": 60}),
        json!({"op": "upgrade", "id": plain, "text": "changed"}),
        json!({"op": "upgrade", "id": plain, "wake": true}),
        upgrade(foreign),
        upgrade(foreign + 1000),
        upgrade(prompt),
        upgrade(waking),
    ] {
        assert_eq!(
            unasked(&setup, main, &request).await,
            Err(Fault::Invalid),
            "{request}"
        );
    }
    assert_eq!(
        parsed(
            setup
                .execute(r#"/schedule {"op":"cancel","id":1,"id":2}"#)
                .await
        ),
        Err(Fault::Invalid),
        "duplicate fields"
    );
    assert_eq!(
        (approvals(&setup).await, schedules(&setup).await),
        (asked, kept),
        "malformed requests ask and store nothing"
    );
    assert!(stored(&setup, foreign).await.is_some());
    assert_eq!(woken(&setup, plain).await, Some((false, None)));
    assert_eq!(woken(&setup, prompt).await, Some((false, None)));
    setup.harness.finish().await;
}

impl Thread {
    /// A running turn of the main chat `depth` steps after `root`, itself
    /// when 0, that a `cause` event started.
    async fn automatic(setup: &Setup, cause: &str, root: i64, depth: i16) -> Self {
        let (bot, session) = (setup.bot, setup.session);
        let cause = appended(setup, bot, session, cause, "Check the deploy.").await;
        let turn = appended(setup, bot, session, "ai_started", &cause.to_string()).await;
        setup.update(turn, false, HOUR).await;
        let root = if root == 0 { turn } else { root };
        chained(setup.pool(), turn, root, depth).await;
        Self { bot, session, turn }
    }
}

/// A turn that no message started asks, creates, upgrades, and cancels as the
/// user's does. Only what it creates counts, and only once it is created: a
/// denied one leaves the budget as it was.
#[tokio::test]
async fn automatic_turns_schedule_like_the_users() {
    let setup = Setup::start().await;
    let device = setup.device.id;
    let (kept, _) = approved(&setup, Thread::main(&setup), &reminder("kept", 600), device).await;
    let plain = legacy(&setup, device, None, "reminder", "plain", 700, None).await;
    let next = json!({"op": "create", "kind": "prompt", "text": "Look again.",
                      "after_seconds": 600, "repeat": "daily"});
    for (cause, created) in [("scheduled", reminder("again", 600)), ("report", next)] {
        let automatic = Thread::automatic(&setup, cause, 0, 1).await;
        let (task, denied) = asking(&setup, automatic, &created).await;
        assert_eq!(setup.chat.decide(device, denied, false).await, Ok(None));
        assert_eq!(parsed(finished(task).await), Err(Fault::Forbidden));
        assert_eq!(begun(setup.pool(), automatic.turn).await, 0, "{cause}");
        let (id, approval) = approved(&setup, automatic, &created, device).await;
        assert_eq!(sponsor(&setup, id).await, Some((device, approval)));
        assert_eq!(begun(setup.pool(), automatic.turn).await, 1, "{cause}");
    }

    let woken_turn = Thread::automatic(&setup, "check_back", 0, 1).await;
    let (task, approval) = asking(&setup, woken_turn, &upgrade(plain)).await;
    assert_eq!(setup.chat.decide(device, approval, true).await, Ok(None));
    parsed(finished(task).await).expect("upgraded");
    assert_eq!(woken(&setup, plain).await.map(|(wake, _)| wake), Some(true));
    assert_eq!(
        unasked(&setup, woken_turn, &json!({"op": "cancel", "id": kept})).await,
        Ok(json!({"id": kept, "cancelled": true}))
    );
    assert_eq!(
        begun(setup.pool(), woken_turn.turn).await,
        0,
        "nothing new was started"
    );
    setup.harness.finish().await;
}

/// Four steps after the user, or once the turns of one root started 24 things,
/// an automatic turn creates nothing more and nobody is asked. Everything else
/// still works there, and the user's own turn has no such limit.
#[tokio::test]
async fn automatic_turns_create_only_within_their_chain() {
    let setup = Setup::start().await;
    let (device, root) = (setup.device.id, setup.turn);
    let main = Thread::main(&setup);
    let (kept, _) = approved(&setup, main, &reminder("kept", 600), device).await;
    let deep = Thread::automatic(&setup, "scheduled", root, 4).await;
    let asked = approvals(&setup).await;
    let before = setup.log().await.len();
    let limited = Err(Fault::Limited);
    assert_eq!(
        unasked(&setup, deep, &reminder("deeper", 600)).await,
        limited
    );
    assert_eq!(
        setup.log().await[before..],
        [entry("error", 0, device, "limited")]
    );
    let listed = unasked(&setup, deep, &json!({"op": "list"})).await;
    assert_eq!(ids(&listed.expect("list")), [kept]);

    spent(setup.pool(), root, 23).await;
    let last = Thread::automatic(&setup, "job_done", root, 0).await;
    let (first, asked_first) = asking(&setup, last, &reminder("the last", 600)).await;
    let (second, asked_second) = {
        let task = spawn_in(&setup, last, &reminder("one more", 600));
        (task, setup.pending(last.turn, asked_first).await)
    };
    // Both were asked while there was room for one.
    for approval in [asked_first, asked_second] {
        assert_eq!(setup.chat.decide(device, approval, true).await, Ok(None));
    }
    let mut outcomes = [
        parsed(finished(first).await).map(drop),
        parsed(finished(second).await).map(drop),
    ];
    outcomes.sort_by_key(Result::is_err);
    assert_eq!(outcomes, [Ok(()), Err(Fault::Limited)]);
    assert_eq!(begun(setup.pool(), root).await, 24);
    assert_eq!(unasked(&setup, last, &reminder("late", 600)).await, limited);
    assert_eq!(
        unasked(&setup, last, &json!({"op": "cancel", "id": kept})).await,
        Ok(json!({"id": kept, "cancelled": true}))
    );
    assert_eq!(approvals(&setup).await, asked + 2);

    // The user writes again.
    setup.update(root, false, HOUR).await;
    approved(&setup, main, &reminder("fresh", 600), device).await;
    assert_eq!(begun(setup.pool(), root).await, 24, "not counted");
    setup.harness.finish().await;
}

/// Adds another chat of `bot`.
async fn extra_chat(setup: &Setup, bot: i64) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary) VALUES ($1, false) RETURNING id",
    )
    .bind(bot)
    .fetch_one(setup.pool())
    .await
    .expect("add chat")
}

/// Runs of schedules may open chats, each with room for schedules of its own.
/// So a bot has at most 64 that automatic turns made, in all of its chats
/// together, also when two of them create at the same moment. Neither the
/// user's turns nor other bots are held up by them.
#[tokio::test]
async fn automatic_schedules_of_a_bot_are_capped_across_its_chats() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let bot = setup.bot;
    for _ in 0..3 {
        let session = extra_chat(&setup, bot).await;
        let made = Thread::running(&setup, bot, session).await;
        chained(setup.pool(), made.turn, made.turn, 1).await;
        sqlx::query(
            "WITH a AS (INSERT INTO croffle.approvals \
                 (session_id, requested_by, action, ai_turn, state, decided_by, decided_at) \
                 SELECT $1, $2, 'fixture', $3, 'approved', $2, now() FROM generate_series(1, 21) \
                 RETURNING id) \
             INSERT INTO croffle.schedules \
                 (session_id, device_id, approval_id, bot_id, kind, body, due_at, zone, \
                  recurrence, wake) \
             SELECT $1, $2, a.id, $4, 'prompt', 'x', now() + interval '1 day', 'UTC', 'once', \
                    true FROM a",
        )
        .bind(session)
        .bind(setup.device.id)
        .bind(made.turn)
        .bind(bot)
        .execute(setup.pool())
        .await
        .expect("store schedules");
    }
    assert_eq!(schedules(&setup).await, 63);

    let mut runs = Vec::new();
    for _ in 0..2 {
        let session = extra_chat(&setup, bot).await;
        let run = Thread::running(&setup, bot, session).await;
        chained(setup.pool(), run.turn, run.turn, 1).await;
        runs.push(run);
    }
    // Both have passed the early check when they wait for the bot.
    let mut held = setup.pool().begin().await.expect("begin");
    sqlx::query("SELECT 1 FROM croffle.bots WHERE id = $1 FOR NO KEY UPDATE")
        .bind(bot)
        .execute(&mut *held)
        .await
        .expect("hold the bot");
    let request = reminder("one more", 600);
    let calls = [runs[0], runs[1]].map(|run| spawn_in(&setup, run, &request));
    blocked(setup.pool(), 2).await;
    // They hold no chat meanwhile: a turn that starts a command locks the bot
    // and then the chat.
    sqlx::query("SELECT 1 FROM croffle.sessions WHERE id = ANY ($1) FOR NO KEY UPDATE NOWAIT")
        .bind([runs[0].session, runs[1].session])
        .execute(&mut *held)
        .await
        .expect("the chats are free");
    held.commit().await.expect("free the bot");
    let mut outcomes = Vec::new();
    for call in calls {
        outcomes.push(parsed(finished(call).await).map(drop));
    }
    outcomes.sort_by_key(Result::is_err);
    assert_eq!(outcomes, [Ok(()), Err(Fault::Limited)]);
    assert_eq!(schedules(&setup).await, 64);

    schedule(&setup, request.clone()).await.expect("the user's");
    let other = Thread::second(&setup).await;
    chained(setup.pool(), other.turn, other.turn, 1).await;
    unasked(&setup, other, &request)
        .await
        .expect("another bot's");

    // Under Manual nobody is asked for one that could not be made.
    setup.store_approvals(bot, &["schedules"]).await;
    let asked = approvals(&setup).await;
    assert_eq!(
        unasked(&setup, runs[0], &request).await,
        Err(Fault::Limited)
    );
    assert_eq!(approvals(&setup).await, asked);
    setup.harness.finish().await;
}

/// A guest would be gone from the chat at the due time, so it creates and
/// upgrades nothing there. The rest works as for any turn.
#[tokio::test]
async fn a_guest_creates_no_schedule_but_may_do_the_rest() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let device = setup.device.id;
    let kept = schedule(&setup, reminder("kept", 600)).await.expect("kept");
    let plain = legacy(&setup, device, None, "reminder", "plain", 700, None).await;
    let own = Thread::second(&setup).await;
    let turn = appended(&setup, own.bot, setup.session, "ai_started", "").await;
    setup.update(turn, false, HOUR).await;
    let guest = Thread {
        bot: own.bot,
        session: setup.session,
        turn,
    };
    let asked = approvals(&setup).await;
    for request in [reminder("again", 600), upgrade(plain)] {
        assert_eq!(
            unasked(&setup, guest, &request).await,
            Err(Fault::Forbidden),
            "{request}"
        );
    }
    assert_eq!(approvals(&setup).await, asked);
    assert_eq!(woken(&setup, plain).await, Some((false, None)));
    let listed = unasked(&setup, guest, &json!({"op": "list"})).await;
    assert_eq!(ids(&listed.expect("list")).len(), 2);
    unasked(&setup, guest, &json!({"op": "cancel", "id": kept["id"]}))
        .await
        .expect("cancelled");
    for (action, field) in [
        (r#"/bots {"op":"list"}"#.to_owned(), "bots"),
        (
            format!(
                "/bots {}",
                json!({"op": "send", "target": setup.bot, "text": "Done here."})
            ),
            "jobs",
        ),
        (r#"/notify {"op":"list"}"#.to_owned(), "chats"),
        (r#"/job {"op":"list"}"#.to_owned(), "jobs"),
    ] {
        let call = setup.spawn_in(guest.bot, guest.session, guest.turn, &action);
        let answer = parsed(finished(call).await).expect("allowed");
        assert!(answer[field].is_array(), "{action}: {answer}");
    }
    setup.harness.finish().await;
}

/// In auto mode a creation asks no one: the exact schedule is stored with
/// an approved row bound to the requesting device, the turn, and the time
/// of the call, and logged as an ordinary tool call. An automatic turn does the
/// same.
#[tokio::test]
async fn auto_mode_binds_schedules_to_the_requesting_device() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let device = setup.device.id;
    let before = setup.log().await.len();
    let created = schedule(&setup, reminder("물 마시기", 60))
        .await
        .expect("created");
    let id = created["id"].as_i64().expect("schedule ID");
    assert_eq!(
        (&created["kind"], &created["text"], &created["repeat"]),
        (&json!("reminder"), &json!("물 마시기"), &json!("once"))
    );
    assert_eq!(
        setup.log().await[before..],
        [
            entry("ai_tool", 0, device, "/schedule create"),
            entry("result", 0, device, "ok"),
        ],
        "no approval events"
    );
    let row = stored(&setup, id).await.expect("stored");
    assert_eq!((row.0, row.1), (setup.session, device));
    assert_eq!(created["wake"], true);
    assert_eq!(woken(&setup, id).await, Some((true, Some(setup.turn))));
    let (state, requested_by, decided_by, ai_turn, delay): (
        String,
        i64,
        Option<i64>,
        Option<i64>,
        f64,
    ) = sqlx::query_as(
        "SELECT a.state, a.requested_by, a.decided_by, a.ai_turn, \
                extract(epoch FROM s.due_at - a.decided_at)::float8 \
         FROM croffle.schedules s JOIN croffle.approvals a ON a.id = s.approval_id \
         WHERE s.id = $1",
    )
    .bind(id)
    .fetch_one(setup.pool())
    .await
    .expect("read binding");
    assert_eq!(
        (state.as_str(), requested_by, decided_by, ai_turn),
        ("approved", device, Some(device), Some(setup.turn))
    );
    assert!(
        (60.0..=61.0).contains(&delay),
        "due {delay}s after the call"
    );
    shows(
        &requested(&setup, row.2).await,
        &[
            "\nafter: 60 seconds from approval\n",
            "\nrepeat: once\n",
            &format!("\ntext ({} bytes):\n물 마시기", "물 마시기".len()),
        ],
    );
    let pending: i64 =
        sqlx::query_scalar("SELECT count(*) FROM croffle.approvals WHERE state = 'pending'")
            .fetch_one(setup.pool())
            .await
            .expect("count pending");
    assert_eq!(pending, 0);

    // A refused creation stores no approval.
    let asked = approvals(&setup).await;
    let past = from_now(&setup, "UTC", "-1 hour").await;
    assert_eq!(
        schedule(
            &setup,
            json!({"op": "create", "kind": "reminder", "text": "late", "at": past})
        )
        .await,
        Err(Fault::Invalid)
    );
    assert_eq!(approvals(&setup).await, asked);

    // A legacy reminder still needs its own upgrade call, which the
    // requesting device's call grants; it keeps the original request.
    let (bot, session) = (setup.bot, setup.session);
    let user = appended(&setup, bot, session, "user", "Remind me to stretch.").await;
    let earlier = appended(&setup, bot, session, "ai_started", &user.to_string()).await;
    let stretch = legacy(
        &setup,
        device,
        Some(earlier),
        "reminder",
        "stretch",
        600,
        None,
    )
    .await;
    let (_, original) = sponsor(&setup, stretch).await.expect("legacy reminder");
    let before = setup.log().await.len();
    let upgraded = schedule(&setup, upgrade(stretch)).await.expect("upgraded");
    assert_eq!(
        (&upgraded["id"], &upgraded["text"], &upgraded["wake"]),
        (&json!(stretch), &json!("stretch"), &json!(true))
    );
    assert_eq!(
        setup.log().await[before..],
        [
            entry("ai_tool", 0, device, "/schedule upgrade"),
            entry("result", 0, device, "ok"),
        ]
    );
    assert_eq!(woken(&setup, stretch).await, Some((true, Some(earlier))));
    let (sponsored, approval) = sponsor(&setup, stretch).await.expect("upgraded");
    assert_eq!(sponsored, device);
    assert_ne!(approval, original, "bound to its own approved row");
    assert_eq!(
        sqlx::query_as::<_, (String, Option<i64>, Option<i64>)>(
            "SELECT state, decided_by, ai_turn FROM croffle.approvals WHERE id = $1"
        )
        .bind(approval)
        .fetch_one(setup.pool())
        .await
        .expect("read binding"),
        ("approved".to_owned(), Some(device), Some(setup.turn))
    );

    // So do a scheduled prompt's and a reminder's check-back turn.
    let plain = legacy(&setup, device, None, "reminder", "plain", 600, None).await;
    let scheduled = Thread::automatic(&setup, "scheduled", 0, 1).await;
    unasked(&setup, scheduled, &json!({"op": "cancel", "id": id}))
        .await
        .expect("cancelled");
    unasked(&setup, scheduled, &upgrade(plain))
        .await
        .expect("upgraded");
    let check_back = Thread::automatic(&setup, "check_back", 0, 1).await;
    unasked(&setup, check_back, &reminder("again", 600))
        .await
        .expect("created");
    assert_eq!(schedules(&setup).await, 3);
    assert_eq!(woken(&setup, plain).await.map(|(wake, _)| wake), Some(true));
    assert!(
        setup
            .log()
            .await
            .iter()
            .all(|(kind, ..)| !kind.starts_with("approval_")),
        "nothing asked"
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn devices_list_and_cancel_without_the_ai() {
    let setup = Setup::start().await;
    let device = setup.device.id;
    let main = Thread::main(&setup);
    let (fired, _) = approved(&setup, main, &reminder("stand up", 600), device).await;
    let (dropped, _) = approved(&setup, main, &reminder("skipped", 600), device).await;
    let at = day(&setup, "UTC", "2 days 09:00").await;
    let daily = json!({"op": "create", "kind": "prompt", "text": "Report the costs.",
                       "at": at, "repeat": "daily"});
    let (recurring, _) = approved(&setup, main, &daily, device).await;
    let second = Thread::second(&setup).await;
    let (foreign, _) = approved(&setup, second, &reminder("elsewhere", 600), device).await;
    let session = setup.session;

    // Any active device lists a chat's schedules as the tool does.
    let listed = schedule(&setup, json!({"op": "list"})).await.expect("list");
    assert_eq!(ids(&listed).len(), 3);
    let key = setup.other.key.as_str();
    let response = post(
        &setup,
        Some(key),
        &json!({"session_id": session, "op": "list"}),
    )
    .await;
    assert_eq!(body(&response), listed);
    let page = schedule(&setup, json!({"op": "list", "limit": 1, "offset": 1}))
        .await
        .expect("list page");
    let response = post(
        &setup,
        Some(key),
        &json!({"session_id": session, "op": "list", "limit": 1, "offset": 1}),
    )
    .await;
    assert_eq!(body(&response), page);

    // Nodes, unauthenticated callers, creations, and other chats' IDs
    // change nothing.
    let cancel = json!({"session_id": session, "op": "cancel", "id": recurring});
    for request in [json!({"session_id": session, "op": "list"}), cancel] {
        post(&setup, Some(setup.node.key.as_str()), &request)
            .await
            .assert_json(403, r#"{"error":"forbidden"}"#);
        post(&setup, None, &request)
            .await
            .assert_json(401, r#"{"error":"unauthorized"}"#);
    }
    let asked = approvals(&setup).await;
    for request in [
        json!({"session_id": session, "op": "create", "kind": "reminder", "text": "x",
               "after_seconds": 60}),
        json!({"session_id": session, "op": "cancel", "id": foreign}),
        json!({"session_id": session, "op": "list", "limit": 11}),
        json!({"session_id": session, "op": "upgrade", "id": fired}),
        json!({"op": "list"}),
    ] {
        post(&setup, Some(key), &request)
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
    }
    assert_eq!(approvals(&setup).await, asked);
    assert_eq!(schedules(&setup).await, 4);

    // A cancelled recurring prompt and reminder are gone at once.
    for id in [recurring, dropped] {
        let request = json!({"session_id": session, "op": "cancel", "id": id});
        let response = post(&setup, Some(key), &request).await;
        assert_eq!(body(&response), json!({"id": id, "cancelled": true}));
        post(&setup, Some(key), &request)
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
        assert_eq!(stored(&setup, id).await, None);
    }
    assert!(stored(&setup, foreign).await.is_some());

    // Once due, only the reminder still active fires: as the check-back
    // turn it wakes, once the chat is free. Without an AI that turn fails,
    // and the note itself stays in the chat.
    sqlx::query("UPDATE croffle.schedules SET due_at = now() - interval '1 second' WHERE id = $1")
        .bind(fired)
        .execute(setup.pool())
        .await
        .expect("make due");
    assert_eq!(
        croffle_engine::chat::schedule::pass(&setup.chat, &setup.channels).await,
        Ok(0),
        "the chat's turn still runs"
    );
    assert!(stored(&setup, fired).await.is_some());
    setup.update(setup.turn, false, -1.0).await;
    let delivered = croffle_engine::chat::schedule::pass(&setup.chat, &setup.channels)
        .await
        .expect("deliver due schedules");
    assert_eq!(delivered, 1);
    let log = setup.log().await;
    let reminders: Vec<String> = log
        .iter()
        .filter(|(kind, ..)| ["reminder", "scheduled", "check_back"].contains(&kind.as_str()))
        .map(|(kind, approval, actor, text)| format!("{kind} {approval} {actor} {text}"))
        .collect();
    assert_eq!(reminders, [format!("check_back 0 {device} stand up")]);
    let at = log
        .iter()
        .position(|(kind, ..)| kind == "check_back")
        .expect("check-back");
    let check_back: i64 = sqlx::query_scalar(
        "SELECT max(cursor) FROM croffle.events WHERE session_id = $1 AND kind = 'check_back'",
    )
    .bind(session)
    .fetch_one(setup.pool())
    .await
    .expect("read check-back cursor");
    assert_eq!(
        log[at + 1],
        entry("ai_started", 0, device, &check_back.to_string())
    );
    assert_eq!(
        log.last().map(|(kind, ..)| kind.as_str()),
        Some("ai_failed"),
        "{log:?}"
    );
    assert!(!log[at..].iter().any(|(kind, ..)| kind == "user"));
    assert_eq!(stored(&setup, fired).await, None);
    assert_eq!(
        croffle_engine::chat::schedule::pass(&setup.chat, &setup.channels).await,
        Ok(0)
    );
    setup.harness.finish().await;
}

/// The approval of a prompt that opens a chat for each run says so, and
/// every answer tells which of the two a schedule does.
#[tokio::test]
async fn a_new_chat_for_each_run_is_shown_for_approval_and_listed() {
    let setup = Setup::start().await;
    let main = Thread::main(&setup);
    let prompt = |new_chat: Value| {
        json!({"op": "create", "kind": "prompt", "text": "Sum up the news.",
               "after_seconds": 3600, "new_chat": new_chat})
    };
    let (task, approval) = asking(&setup, main, &prompt(json!(true))).await;
    shows(
        &requested(&setup, approval).await,
        &["in a new chat opened for each run, with the same bots"],
    );
    assert_eq!(
        setup.chat.decide(setup.other.id, approval, true).await,
        Ok(None)
    );
    let apart = parsed(finished(task).await).expect("created");
    assert_eq!(apart["new_chat"], true);

    let (task, approval) = asking(&setup, main, &prompt(Value::Null)).await;
    assert!(!requested(&setup, approval).await.contains("new chat"));
    assert_eq!(
        setup.chat.decide(setup.other.id, approval, true).await,
        Ok(None)
    );
    let here = parsed(finished(task).await).expect("created");
    assert_eq!(here["new_chat"], false);

    let listed = schedule(&setup, json!({"op": "list"})).await.expect("list");
    assert_eq!(listed["schedules"], json!([apart, here]));
    setup.harness.finish().await;
}

/// The chat of a channel connection or of a connected app may schedule
/// prompts like any other, also ones that open a chat for each run.
#[tokio::test]
async fn channel_and_connected_app_chats_schedule_new_chats_too() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    for (channel_only, connected_app) in [(true, false), (false, true)] {
        let session: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.sessions (bot_id, is_primary, channel_only, connected_app) \
             VALUES ($1, false, $2, $3) RETURNING id",
        )
        .bind(setup.bot)
        .bind(channel_only)
        .bind(connected_app)
        .fetch_one(setup.pool())
        .await
        .expect("add chat");
        let thread = Thread::running(&setup, setup.bot, session).await;
        for new_chat in [true, false] {
            let request = json!({"op": "create", "kind": "prompt", "text": "Sum up the news.",
                                 "after_seconds": 3600, "new_chat": new_chat});
            let created = unasked(&setup, thread, &request).await.expect("created");
            assert_eq!(created["new_chat"], new_chat, "channel {channel_only}");
        }
    }
    setup.harness.finish().await;
}

/// In a chat a repeating schedule opened, the user lists and cancels that
/// schedule, and no other of its home chat. It takes no place there.
#[tokio::test]
async fn a_chat_a_schedule_opened_manages_that_schedule_alone() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let daily = json!({"op": "create", "kind": "prompt", "text": "Sum up the news.",
                       "after_seconds": 3600, "repeat": "daily", "new_chat": true});
    let news = schedule(&setup, daily.clone()).await.expect("created");
    let other = schedule(&setup, daily).await.expect("created");
    let run = Thread::second(&setup).await;
    let stranger: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary) VALUES ($1, false) RETURNING id",
    )
    .bind(setup.bot)
    .fetch_one(setup.pool())
    .await
    .expect("add chat");
    sqlx::query("UPDATE croffle.sessions SET schedule_id = $2 WHERE id = $1")
        .bind(run.session)
        .bind(news["id"].as_i64())
        .execute(setup.pool())
        .await
        .expect("link chat");

    let listed = unasked(&setup, run, &json!({"op": "list"})).await;
    let expected = json!({"schedules": [news], "next": null});
    assert_eq!(listed, Ok(expected.clone()));
    let key = Some(setup.device.key.as_str());
    let list = |session: i64| json!({"session_id": session, "op": "list"});
    assert_eq!(body(&post(&setup, key, &list(run.session)).await), expected);
    assert_eq!(
        body(&post(&setup, key, &list(stranger)).await),
        json!({"schedules": [], "next": null})
    );

    let cancel = json!({"op": "cancel", "id": news["id"]});
    assert_eq!(
        unasked(&setup, run, &json!({"op": "cancel", "id": other["id"]})).await,
        Err(Fault::Invalid)
    );
    let mut foreign = cancel.clone();
    foreign["session_id"] = json!(stranger);
    post(&setup, key, &foreign)
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);
    assert_eq!(schedules(&setup).await, 2);
    unasked(&setup, run, &cancel).await.expect("cancelled");
    let left = schedule(&setup, json!({"op": "list"})).await.expect("list");
    assert_eq!(left["schedules"], json!([other]));
    let link: Option<i64> =
        sqlx::query_scalar("SELECT schedule_id FROM croffle.sessions WHERE id = $1")
            .bind(run.session)
            .fetch_one(setup.pool())
            .await
            .expect("the chat stays");
    assert_eq!(link, None);

    // The same through the route.
    sqlx::query("UPDATE croffle.sessions SET schedule_id = $2 WHERE id = $1")
        .bind(run.session)
        .bind(other["id"].as_i64())
        .execute(setup.pool())
        .await
        .expect("link chat");
    let cancel = json!({"session_id": run.session, "op": "cancel", "id": other["id"]});
    assert_eq!(
        body(&post(&setup, key, &cancel).await),
        json!({"id": other["id"], "cancelled": true})
    );
    assert_eq!(schedules(&setup).await, 0);
    setup.harness.finish().await;
}

#[tokio::test]
async fn legacy_reminders_upgrade_only_as_approved() {
    let setup = Setup::start().await;
    let (device, other) = (setup.device.id, setup.other.id);
    let main = Thread::main(&setup);
    let (bot, session) = (setup.bot, setup.session);
    let pass = || croffle_engine::chat::schedule::pass(&setup.chat, &setup.channels);

    // Approved in an earlier turn, before reminders woke the AI.
    let user = appended(&setup, bot, session, "user", "Remind me hourly to drink.").await;
    let earlier = appended(&setup, bot, session, "ai_started", &user.to_string()).await;
    let hourly = legacy(
        &setup,
        device,
        Some(earlier),
        "reminder",
        TEXT,
        600,
        Some(3600),
    )
    .await;
    let (_, original) = sponsor(&setup, hourly).await.expect("legacy reminder");
    let listed = schedule(&setup, json!({"op": "list"})).await.expect("list");
    let view = listed["schedules"][0].clone();
    assert_eq!(
        (
            &view["id"],
            &view["wake"],
            &view["repeat"],
            &view["every_seconds"]
        ),
        (
            &json!(hourly),
            &json!(false),
            &json!("interval"),
            &json!(3600)
        )
    );
    let at = view["at"].as_str().expect("at").to_owned();

    // The device sees which reminder wakes the AI from now on, with its
    // unchanged time and text; a denial keeps it plain.
    let (task, denied) = asking(&setup, main, &upgrade(hourly)).await;
    let text = requested(&setup, denied).await;
    assert!(
        text.starts_with(&format!(
            "/schedule upgrade reminder {hourly} in this chat."
        )),
        "{text}"
    );
    shows(
        &text,
        &[
            &format!("\nat: {at}\n"),
            "\nzone: UTC\n",
            "\nrepeat: interval every 3600 seconds\n",
        ],
    );
    assert!(
        text.ends_with(&format!("\ntext ({} bytes):\n{TEXT}", TEXT.len())),
        "the whole text comes last: {text}"
    );
    assert_eq!(setup.chat.decide(other, denied, false).await, Ok(None));
    assert_eq!(parsed(finished(task).await), Err(Fault::Forbidden));
    assert_eq!(woken(&setup, hourly).await, Some((false, None)));
    assert_eq!(sponsor(&setup, hourly).await, Some((device, original)));

    // An occurrence delivered while the upgrade waits is plain text, and
    // the approval comes too late: the reminder stays as it was.
    let (task, raced) = asking(&setup, main, &upgrade(hourly)).await;
    sqlx::query(
        "UPDATE croffle.schedules SET due_at = due_at - interval '601 seconds' WHERE id = $1",
    )
    .bind(hourly)
    .execute(setup.pool())
    .await
    .expect("make due");
    assert_eq!(pass().await, Ok(1));
    assert_eq!(setup.chat.decide(other, raced, true).await, Ok(None));
    assert_eq!(parsed(finished(task).await), Err(Fault::Conflict));
    assert_eq!(
        of(&setup, raced).await.last(),
        Some(&entry("error", raced, other, "conflict"))
    );
    assert_eq!(woken(&setup, hourly).await, Some((false, None)));
    assert_eq!(sponsor(&setup, hourly).await, Some((device, original)));
    let plain: Vec<(String, i64, i64, String)> = setup
        .log()
        .await
        .into_iter()
        .filter(|(kind, ..)| kind == "reminder" || kind == "check_back")
        .collect();
    assert_eq!(plain, [entry("reminder", 0, device, TEXT)]);

    // So is one cancelled while its upgrade waits.
    let once = legacy(&setup, device, Some(earlier), "reminder", "once", 600, None).await;
    let (task, gone) = asking(&setup, main, &upgrade(once)).await;
    let cancel = json!({"session_id": session, "op": "cancel", "id": once});
    assert_eq!(
        body(&post(&setup, Some(setup.other.key.as_str()), &cancel).await),
        json!({"id": once, "cancelled": true})
    );
    assert_eq!(setup.chat.decide(other, gone, true).await, Ok(None));
    assert_eq!(parsed(finished(task).await), Err(Fault::Conflict));
    assert_eq!(stored(&setup, once).await, None);

    // Approved again, it wakes the AI on its unchanged timing. The new
    // decider sponsors it, and it still remembers the request it was
    // first approved for.
    let listed = schedule(&setup, json!({"op": "list"})).await.expect("list");
    let mut view = listed["schedules"][0].clone();
    assert_eq!(view["id"], hourly);
    let due = stored(&setup, hourly).await.expect("hourly").8;
    let (task, approval) = asking(&setup, main, &upgrade(hourly)).await;
    assert_eq!(setup.chat.decide(other, approval, true).await, Ok(None));
    let upgraded = parsed(finished(task).await).expect("upgraded");
    view["wake"] = json!(true);
    assert_eq!(upgraded, view);
    assert_eq!(
        of(&setup, approval).await.last(),
        Some(&entry(
            "result",
            approval,
            other,
            &format!("schedule {hourly} upgraded")
        ))
    );
    assert_eq!(woken(&setup, hourly).await, Some((true, Some(earlier))));
    assert_eq!(sponsor(&setup, hourly).await, Some((other, approval)));
    assert_eq!(stored(&setup, hourly).await.expect("hourly").8, due);
    let listed = schedule(&setup, json!({"op": "list"})).await.expect("list");
    assert_eq!(listed["schedules"][0], view);

    // Once is enough, and it leaves with its new sponsor.
    let asked = approvals(&setup).await;
    assert_eq!(
        unasked(&setup, main, &upgrade(hourly)).await,
        Err(Fault::Invalid)
    );
    assert_eq!(approvals(&setup).await, asked);
    Auth::new(setup.pool().clone())
        .revoke(other)
        .await
        .expect("revoke the new sponsor");
    assert_eq!(stored(&setup, hourly).await, None);
    setup.harness.finish().await;
}

/// Over the automatic fallback, a reminder waits while its bot's saved
/// policy keeps schedules manual; a policy saved meanwhile decides the next
/// creation of the same turn and approves nothing. The turn the reminder
/// wakes follows the same policy, for a creation as for its risky commands.
#[tokio::test]
async fn reminders_follow_their_bots_saved_policy() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let (device, other) = (setup.device.id, setup.other.id);
    let main = Thread::main(&setup);
    setup.store_approvals(setup.bot, &["schedules"]).await;
    let (held_task, held) = asking(&setup, main, &reminder("stretch", 600)).await;

    setup.store_approvals(setup.bot, &[]).await;
    let created = unasked(&setup, main, &reminder("drink water", 600))
        .await
        .expect("created");
    let id = created["id"].as_i64().expect("schedule ID");
    assert_eq!(sponsor(&setup, id).await.map(|(by, _)| by), Some(device));
    assert_eq!(woken(&setup, id).await, Some((true, Some(setup.turn))));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!held_task.is_finished(), "a saved policy approves nothing");
    assert_eq!(setup.approval(held).await, ("pending".to_owned(), None));
    assert_eq!(setup.chat.decide(other, held, true).await, Ok(None));
    let stretch = parsed(finished(held_task).await).expect("created")["id"]
        .as_i64()
        .expect("schedule ID");
    assert_eq!(sponsor(&setup, stretch).await, Some((other, held)));

    // The turn the reminder wakes.
    let back = Thread::automatic(&setup, "check_back", 0, 1).await;
    unasked(&setup, back, &reminder("again", 600))
        .await
        .expect("created without asking");
    let turn = back.turn;
    setup.store_approvals(setup.bot, &["commands"]).await;
    let task = setup.spawn(turn, RISKY);
    let denied = setup.pending(turn, held).await;
    assert_eq!(requested(&setup, denied).await, RISKY);
    assert_eq!(setup.chat.decide(device, denied, false).await, Ok(None));
    assert_eq!(finished(task).await, Err(Fault::Forbidden));
    assert_eq!(schedules(&setup).await, 3);
    setup.harness.finish().await;
}
