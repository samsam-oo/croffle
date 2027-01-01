//! `/manage` of AI turns, through the tool call, the approval, and
//! `POST /api/manage` as a paired device sends it. Only a bot with the
//! permission may ask, in any turn, and only until that permission is taken
//! away. Then a lookup runs at once and answers what the app shows. With
//! `manage` of the approvals on Auto so does every change that needs nothing
//! from the user, and the log says what it changed. Any other request waits
//! for one device's decision; the device sees the exact request, the shared
//! log only its name; an approved
//! one runs once through the app's own API and answers the turn; and a
//! denied, cancelled, replayed, or strange one changes nothing. What is
//! private goes to the approving device alone. MCP setup has a mode of its
//! own, which includes reading integrations and changing account labels, not
//! grants. Channel
//! connections, which need a platform, and requests from a channel are in
//! `src/ai/tools/manage/tests.rs`, lookups at an integration provider in
//! `src/tests/integrations.rs`, and connected apps in `connect/ask.rs`.
//! Nested in [`super`] for its [`Setup`].

use croffle_engine::node_wire::ALL;

use super::*;
use crate::support::approvals::CATEGORIES;
use crate::support::mcp::{add, add_on, add_stdio, assign, id_of, remove, update, update_on};
use crate::support::{self, RawResponse};

const MANAGE: &str = "/api/manage";
const PERMISSIONS: &str = "/api/ai/permissions";
const URL: &str = "https://mcp.example.com/mcp";

fn action(request: &Value) -> String {
    format!("/manage {request}")
}

/// A turn as its bot, session, and cursor.
type Turn = (i64, i64, i64);

fn main_turn(setup: &Setup) -> Turn {
    (setup.bot, setup.session, setup.turn)
}

/// [`automatic`], but changes wait for an approval; MCP setup does not.
async fn permitted() -> Setup {
    let setup = automatic().await;
    setup.store_approvals(setup.bot, &["manage"]).await;
    setup
}

/// A reply to the user's message with no saved approvals or permissions.
async fn automatic() -> Setup {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    setup.turn = caused(&setup, setup.session, &[setup.bot], "user").await[0];
    setup.start = setup.turn;
    setup
}

/// [`permitted`], with Manage croffle explicitly turned off.
async fn unpermitted() -> Setup {
    let setup = permitted().await;
    permit(&setup, setup.bot, false).await;
    setup
}

/// Turns `/manage` of `bot` on or off as the other device's settings do.
pub(super) async fn permit(setup: &Setup, bot: i64, manage: bool) {
    let body = json!({ "bot_id": bot, "permissions": { "manage": manage } });
    let saved = post(setup, PERMISSIONS, Some(&setup.other.key), &body).await;
    assert_eq!(saved.status, 200, "{saved:?}");
}

/// Whether the settings show `/manage` of `bot` as on.
async fn allowed(setup: &Setup, bot: i64) -> bool {
    let listed = read(setup, PERMISSIONS).await;
    let bots = listed["bots"].as_array().expect("bots");
    let entry = bots.iter().find(|entry| entry["bot_id"] == bot);
    let manage = &entry.expect("the bot's settings")["permissions"]["manage"];
    manage.as_bool().expect("a switch")
}

/// Starts one turn for each of `bots` as the only running ones of
/// `session`, for the setup's device and caused by a new `cause` event;
/// answers them in order.
pub(super) async fn caused(setup: &Setup, session: i64, bots: &[i64], cause: &str) -> Vec<i64> {
    let append = async |bot: i64, kind: &str, text: String| {
        let event = v1::Event {
            kind: kind.to_owned(),
            bot_id: bot,
            session_id: session,
            text,
            ..v1::Event::default()
        };
        let stored = setup.events.append(setup.device.id, event).await;
        stored.expect("append event").cursor
    };
    let cursor = append(bots[0], cause, "Set it up.".to_owned()).await;
    let mut turns = Vec::new();
    for bot in bots {
        turns.push(append(*bot, "ai_started", cursor.to_string()).await);
    }
    sqlx::query(
        "UPDATE croffle.sessions SET ai_turn = $2, parallel_turns = $3, \
         cancel_requested = false, lease = nextval('croffle.session_leases'), \
         lease_expires = now() + interval '1 hour' WHERE id = $1",
    )
    .bind(session)
    .bind(turns[0])
    .bind(&turns[1..])
    .execute(setup.pool())
    .await
    .expect("lease session");
    turns
}

/// What `request` in `turn` ends with, which must ask nobody.
async fn unasked(
    setup: &Setup,
    (bot, session, turn): Turn,
    request: &Value,
) -> Result<String, Fault> {
    let before = approvals(setup).await;
    let ended = finished(setup.spawn_in(bot, session, turn, &action(request))).await;
    assert_eq!(approvals(setup).await, before, "{request} asks nobody");
    ended
}

async fn send(setup: &Setup, key: Option<&str>, body: &Value) -> RawResponse {
    post(setup, MANAGE, key, body).await
}

async fn post(setup: &Setup, path: &str, key: Option<&str>, body: &Value) -> RawResponse {
    let mut headers = vec!["Content-Type: application/json".to_owned()];
    headers.extend(key.map(|key| format!("Authorization: Bearer {key}")));
    let headers: Vec<&str> = headers.iter().map(String::as_str).collect();
    let addr = setup.harness.addr();
    support::request_with_body(addr, "POST", path, &headers, &body.to_string()).await
}

fn approval(id: i64) -> Value {
    json!({ "approval_id": id, "action": "approve", "values": {} })
}

/// The JSON body of a `GET` of `path` by the setup's device.
async fn read(setup: &Setup, path: &str) -> Value {
    let key = format!("Authorization: Bearer {}", setup.device.key);
    let response = support::request(setup.harness.addr(), "GET", path, &[&key]).await;
    assert_eq!(response.status, 200, "{response:?}");
    serde_json::from_str(&response.body).expect("JSON body")
}

/// A request the turn waits on.
pub(super) struct Asked {
    pub(super) call: JoinHandle<Result<String, Fault>>,
    pub(super) approval: i64,
}

impl Asked {
    /// Sends `request` in the setup's turn. Its approval names `op` alone.
    pub(super) async fn new(setup: &Setup, request: &Value) -> Self {
        Self::of(setup, main_turn(setup), request).await
    }

    /// Sends `request` in `turn`.
    async fn of(setup: &Setup, (bot, session, turn): Turn, request: &Value) -> Self {
        let last: i64 = sqlx::query_scalar("SELECT coalesce(max(id), 0) FROM croffle.approvals")
            .fetch_one(setup.pool())
            .await
            .expect("read approvals");
        let call = setup.spawn_in(bot, session, turn, &action(request));
        let approval = setup.pending(turn, last).await;
        let shown: String =
            sqlx::query_scalar("SELECT action FROM croffle.approvals WHERE id = $1")
                .bind(approval)
                .fetch_one(setup.pool())
                .await
                .expect("read approval");
        let op = request["op"].as_str().expect("op");
        assert_eq!(shown, format!("/manage {op}"));
        Self { call, approval }
    }

    /// What the other device is shown before it decides.
    async fn review(&self, setup: &Setup) -> Value {
        let body = json!({ "approval_id": self.approval, "action": "review" });
        let response = send(setup, Some(&setup.other.key), &body).await;
        assert_eq!(response.status, 200, "{response:?}");
        serde_json::from_str(&response.body).expect("JSON body")
    }

    /// Approves as the other device; answers what that device and the turn
    /// get.
    async fn approve(self, setup: &Setup) -> (Value, Value) {
        let response = send(setup, Some(&setup.other.key), &approval(self.approval)).await;
        assert_eq!(response.status, 200, "{response:?}");
        let device: Value = serde_json::from_str(&response.body).expect("JSON body");
        assert_eq!(device["ok"], true, "{device}");
        let decided = ("approved".to_owned(), Some(setup.other.id));
        assert_eq!(setup.approval(self.approval).await, decided);
        let answer = finished(self.call).await.expect("the request ran");
        let answer = serde_json::from_str(&answer).expect("JSON answer");
        (device, answer)
    }
}

/// Asks for `request`, checks its review, and approves it.
async fn run(setup: &Setup, request: &Value) -> Value {
    let asked = Asked::new(setup, request).await;
    let review = asked.review(setup).await;
    assert_eq!(review, json!({ "request": request, "fields": [] }));
    asked.approve(setup).await.1
}

/// Rows of the event log and the approvals that hold `text` anywhere.
async fn kept(setup: &Setup, text: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM croffle.events e WHERE strpos(e::text, $1) > 0) \
         + (SELECT count(*) FROM croffle.approvals a WHERE strpos(a::text, $1) > 0)",
    )
    .bind(text)
    .fetch_one(setup.pool())
    .await
    .expect("search the log")
}

/// The approvals anyone was asked for.
async fn approvals(setup: &Setup) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM croffle.events WHERE kind = 'approval_requested'")
        .fetch_one(setup.pool())
        .await
        .expect("count approvals")
}

async fn bots_named(setup: &Setup, name: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM croffle.bots WHERE name = $1")
        .bind(name)
        .fetch_one(setup.pool())
        .await
        .expect("count bots")
}

fn create(name: &str) -> Value {
    json!({ "op": "create_bot", "body": { "name": name } })
}

#[tokio::test]
async fn a_bot_without_the_permission_asks_nobody_whatever_its_approvals() {
    let setup = unpermitted().await;
    let (alpha, session, _) = setup.chat_of("alpha").await;
    let turn = caused(&setup, session, &[alpha], "user").await[0];
    let requests = [
        json!({ "op": "ai" }),
        json!({ "op": "devices" }),
        create("Uninvited"),
    ];
    let refused = async |turn: Turn| {
        for request in &requests {
            let ended = unasked(&setup, turn, request).await;
            assert_eq!(ended, Err(Fault::Forbidden), "{request}");
        }
    };
    permit(&setup, alpha, false).await;
    for bot in [setup.bot, alpha] {
        assert!(!allowed(&setup, bot).await);
    }
    refused(main_turn(&setup)).await;

    // One bot's permission is no other bot's, whoever has a turn.
    permit(&setup, alpha, true).await;
    setup.store_approvals(alpha, &["manage"]).await;
    assert!(!allowed(&setup, setup.bot).await);
    refused(main_turn(&setup)).await;
    let borrowed = (setup.bot, session, turn);
    assert!(unasked(&setup, borrowed, &requests[0]).await.is_err());
    let log = setup.log().await;
    assert!(
        log.iter().all(|(kind, ..)| !kind.starts_with("approval_")),
        "{log:?}"
    );
    assert_eq!(bots_named(&setup, "Uninvited").await, 0);

    // The permission lets it ask; it approves nothing.
    let asked = Asked::of(&setup, (alpha, session, turn), &create("Invited")).await;
    assert_eq!(asked.review(&setup).await["request"], create("Invited"));
    assert!(!asked.call.is_finished());
    assert_eq!(bots_named(&setup, "Invited").await, 0);
    asked.approve(&setup).await;
    assert_eq!(bots_named(&setup, "Invited").await, 1);
    setup.harness.finish().await;
}

#[tokio::test]
async fn no_bot_gives_itself_or_another_the_permission() {
    let setup = permitted().await;
    let (alpha, session, _) = setup.chat_of("alpha").await;
    permit(&setup, alpha, false).await;
    let turn = caused(&setup, session, &[alpha], "user").await[0];
    let change = |bot: i64| json!({ "bot_id": bot, "permissions": { "manage": true } });
    for (bot, turn) in [
        (setup.bot, main_turn(&setup)),
        (alpha, (alpha, session, turn)),
    ] {
        for op in ["permissions", "set_permissions", PERMISSIONS] {
            for target in [bot, alpha] {
                let request = json!({ "op": op, "body": change(target) });
                assert!(unasked(&setup, turn, &request).await.is_err(), "{request}");
            }
        }
    }
    assert!(!allowed(&setup, alpha).await);

    // Nor does a request the user approves carry it along.
    let mut request = json!({ "op": "set_approvals", "body": change(alpha) });
    request["body"]["approvals"] = json!({
        "commands": "auto", "computer": "auto", "channels": "auto", "soul": "auto",
        "skills": "auto", "schedules": "auto", "bots": "auto", "mcp": "auto",
        "mcp_setup": "auto", "manage": "auto",
    });
    let asked = Asked::new(&setup, &request).await;
    let device = Some(setup.other.key.as_str());
    send(&setup, device, &approval(asked.approval)).await;
    let _ = finished(asked.call).await;
    assert!(!allowed(&setup, alpha).await);

    // Bots created by an approved request get the same default as any other.
    let created = run(&setup, &create("Helper")).await;
    let id = created["bot_id"].as_i64().expect("bot");
    assert!(allowed(&setup, id).await);
    setup.harness.finish().await;
}

#[tokio::test]
async fn taking_the_permission_away_ends_what_waits_for_good() {
    let setup = permitted().await;
    let device = Some(setup.other.key.as_str());
    let (alpha, session, _) = setup.chat_of("alpha").await;
    let turn = caused(&setup, session, &[alpha], "user").await[0];
    permit(&setup, alpha, true).await;
    setup.store_approvals(alpha, &["manage"]).await;
    let kept = Asked::of(&setup, (alpha, session, turn), &create("Kept")).await;
    setup
        .store_approvals(setup.bot, &["commands", "manage"])
        .await;
    let command = setup.spawn(setup.turn, RISKY);
    let ordinary = setup.pending(setup.turn, 0).await;

    // Off, then off and on again before anything could look.
    for back in [false, true] {
        let asked = Asked::new(&setup, &create("Stale")).await;
        permit(&setup, setup.bot, false).await;
        if back {
            permit(&setup, setup.bot, true).await;
        }
        let review = json!({ "approval_id": asked.approval, "action": "review" });
        for body in [&review, &approval(asked.approval)] {
            let late = send(&setup, device, body).await;
            assert_eq!(late.status, 409, "{late:?}");
            assert!(!late.body.contains("Stale"), "{late:?}");
        }
        assert_eq!(finished(asked.call).await, Err(Fault::Forbidden));
        assert_eq!(setup.approval(asked.approval).await.0, "denied");
        let ended: Vec<_> = setup
            .log()
            .await
            .into_iter()
            .filter(|(kind, id, ..)| kind == "approval_denied" && *id == asked.approval)
            .collect();
        let expired = entry("approval_denied", asked.approval, setup.device.id, EXPIRED);
        assert_eq!(ended, [expired]);
        // Nor once the permission is back and the call is gone.
        permit(&setup, setup.bot, true).await;
        let late = send(&setup, device, &approval(asked.approval)).await;
        assert_eq!(late.status, 409, "{late:?}");
    }
    assert_eq!(bots_named(&setup, "Stale").await, 0);

    // Another bot's request and this bot's other approvals wait on.
    assert_eq!(setup.approval(ordinary).await.0, "pending");
    assert!(!command.is_finished());
    command.abort();
    kept.approve(&setup).await;
    assert_eq!(bots_named(&setup, "Kept").await, 1);

    // With the permission back, a new request is asked for as before.
    run(&setup, &create("Fresh")).await;
    assert_eq!(bots_named(&setup, "Fresh").await, 1);
    setup.harness.finish().await;
}

/// The settings always deny what waits as they take the permission away; a
/// row changed by any other hand still shows and runs nothing.
#[tokio::test]
async fn a_permission_that_is_off_or_damaged_lets_nothing_be_seen_or_run() {
    let setup = permitted().await;
    permit(&setup, setup.bot, true).await;
    let device = Some(setup.other.key.as_str());
    let asked = Asked::new(&setup, &create("Guarded")).await;
    let review = json!({ "approval_id": asked.approval, "action": "review" });
    // The permission is looked at before what the user entered.
    let mut filled = approval(asked.approval);
    filled["values"] = json!({ "token": "not asked for" });
    for (stored, status, fault) in [
        (json!({ "manage": false }), 409, Fault::Forbidden),
        (json!({ "manage": "yes" }), 503, Fault::Unavailable),
        (json!({}), 503, Fault::Unavailable),
    ] {
        sqlx::query("UPDATE croffle.settings SET value = $2 WHERE key = $1")
            .bind(format!("bot.{}.permissions", setup.bot))
            .bind(&stored)
            .execute(setup.pool())
            .await
            .expect("change the stored permission");
        for body in [&review, &approval(asked.approval), &filled] {
            let refused = send(&setup, device, body).await;
            assert_eq!(refused.status, status, "{stored:?}: {refused:?}");
            assert!(!refused.body.contains("Guarded"), "{refused:?}");
        }
        let another = unasked(&setup, main_turn(&setup), &create("Guarded")).await;
        assert_eq!(another, Err(fault), "{stored:?}");
        assert_eq!(setup.approval(asked.approval).await.0, "pending");
        assert!(!asked.call.is_finished());
    }

    // Turning it on anew is not for what was asked before.
    permit(&setup, setup.bot, true).await;
    let late = send(&setup, device, &approval(asked.approval)).await;
    assert_eq!(late.status, 409, "{late:?}");
    assert_eq!(finished(asked.call).await, Err(Fault::Forbidden));
    assert_eq!(setup.approval(asked.approval).await.0, "denied");
    assert_eq!(bots_named(&setup, "Guarded").await, 0);
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_request_approved_before_the_permission_went_runs_to_its_end() {
    let setup = permitted().await;
    let page = Some(setup.other.key.as_str());
    let theme = json!({ "op": "theme", "theme": "dark" });
    let asked = Asked::new(&setup, &json!({ "op": "local", "body": theme })).await;
    let id = asked.approval;
    assert_eq!(send(&setup, page, &approval(id)).await.status, 200);
    permit(&setup, setup.bot, false).await;
    assert_eq!(setup.approval(id).await.0, "approved");
    let receipt = json!({ "approval_id": id, "action": "complete", "applied": true });
    assert_eq!(send(&setup, page, &receipt).await.status, 200);
    let applied = json!({ "applied": true }).to_string();
    assert_eq!(finished(asked.call).await, Ok(applied));
    setup.harness.finish().await;
}

/// A turn of `bot` for each way one can start, in a direct chat of its own
/// each: what caused it, where it is no message of the user, also in a
/// conversation that only a channel shows.
async fn turns_of_every_kind(setup: &Setup, bot: i64) -> Vec<Turn> {
    let mut turns = Vec::new();
    for cause in [
        "user",
        "scheduled",
        "check_back",
        "bot_message",
        "assignment",
        "report",
        "channel",
    ] {
        for channel_only in [false, true] {
            let session: i64 = sqlx::query_scalar(
                "INSERT INTO croffle.sessions (bot_id, is_primary, title, channel_only) \
                 VALUES ($1, false, 'Other', $2) RETURNING id",
            )
            .bind(bot)
            .bind(channel_only)
            .fetch_one(setup.pool())
            .await
            .expect("add chat");
            let turn = caused(setup, session, &[bot], cause).await[0];
            turns.push((bot, session, turn));
        }
    }
    turns
}

#[tokio::test]
async fn every_turn_of_a_permitted_bot_may_manage_whatever_started_it() {
    let setup = automatic().await;
    let turns = turns_of_every_kind(&setup, setup.bot).await;
    for (index, turn) in turns.iter().enumerate() {
        let lookup = unasked(&setup, *turn, &json!({ "op": "ai" })).await;
        assert!(lookup.is_ok(), "{lookup:?}");
        let name = format!("Made {index}");
        let made = unasked(&setup, *turn, &create(&name)).await;
        assert!(made.is_ok(), "{made:?}");
        assert_eq!(bots_named(&setup, &name).await, 1);
    }
    // On Manual each of them asks.
    setup.store_approvals(setup.bot, &["manage"]).await;
    for turn in &turns {
        let asked = Asked::of(&setup, *turn, &create("Asked for")).await;
        let denied = setup.chat.decide(setup.other.id, asked.approval, false);
        assert_eq!(denied.await, Ok(None));
        setup.events.notify();
        assert_eq!(finished(asked.call).await, Err(Fault::Forbidden));
    }
    assert_eq!(bots_named(&setup, "Asked for").await, 0);

    // Without the permission no turn may, on Auto either.
    setup.store_approvals(setup.bot, &[]).await;
    permit(&setup, setup.bot, false).await;
    let stored = kept(&setup, "/manage").await;
    for turn in &turns {
        for request in [
            json!({ "op": "ai" }),
            create("Uninvited"),
            json!({ "op": "pair_node" }),
        ] {
            let ended = unasked(&setup, *turn, &request).await;
            assert_eq!(ended, Err(Fault::Forbidden), "{request}");
        }
    }
    assert_eq!(kept(&setup, "/manage").await, stored);
    assert_eq!(bots_named(&setup, "Uninvited").await, 0);

    // In a group, too, each bot needs a permission of its own.
    let (alpha, ..) = setup.chat_of("alpha").await;
    let (bravo, ..) = setup.chat_of("bravo").await;
    let group: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, members, is_primary, title) \
         VALUES ($1, ARRAY[$1, $2], false, 'Room') RETURNING id",
    )
    .bind(alpha)
    .bind(bravo)
    .fetch_one(setup.pool())
    .await
    .expect("add group");
    permit(&setup, alpha, false).await;
    let turns = caused(&setup, group, &[alpha, bravo], "user").await;
    let request = create("From the group");
    let lead = unasked(&setup, (alpha, group, turns[0]), &request).await;
    assert_eq!(lead, Err(Fault::Forbidden));
    let borrowed = unasked(&setup, (bravo, group, turns[0]), &request).await;
    assert!(borrowed.is_err(), "another member's turn");
    let made = unasked(&setup, (bravo, group, turns[1]), &request).await;
    assert!(made.is_ok(), "{made:?}");
    // Nor does a guest, who is no part of the chat, need anything more.
    let guest = caused(&setup, setup.session, &[bravo], "user").await[0];
    let made = unasked(&setup, (bravo, setup.session, guest), &request).await;
    assert!(made.is_ok(), "{made:?}");
    assert_eq!(bots_named(&setup, "From the group").await, 2);
    setup.harness.finish().await;
}

/// The approvals of the setup's turn: text, state, and who decided.
async fn decided(setup: &Setup) -> Vec<(String, String, Option<i64>)> {
    sqlx::query_as(
        "SELECT action, state, decided_by FROM croffle.approvals WHERE ai_turn = $1 ORDER BY id",
    )
    .bind(setup.turn)
    .fetch_all(setup.pool())
    .await
    .expect("read approvals")
}

#[tokio::test]
async fn on_auto_a_change_runs_at_once_and_the_log_says_what_it_changed() {
    let setup = automatic().await;
    let created = alone(&setup, &create("Researcher")).await.expect("a bot");
    let bot = created["bot_id"].as_i64().expect("its ID");
    assert_eq!(bots_named(&setup, "Researcher").await, 1);

    let name = json!({ "op": "node_name", "id": setup.node.id, "body": { "name": "Studio" } });
    let named = alone(&setup, &name).await.expect("a named node");
    assert_eq!(named["name"], "Studio");

    let program = json!({ "command": "/opt/private/tool", "args": ["--home", "/Users/me"] });
    let grant = json!({ "op": "node_scopes", "id": setup.node.id, "body": { "scopes": 17 } });
    alone(&setup, &grant).await.expect("the scopes");
    let stdio = add_stdio(setup.node.id, "Files", program, json!([bot]));
    let server = alone(&setup, &json!({ "op": "change_mcp", "body": stdio })).await;
    let server = server.expect("a server")["id"].clone();
    let removed = json!({ "op": "change_mcp", "body": remove(server.as_str().expect("ID")) });
    assert_eq!(alone(&setup, &removed).await, Ok(json!({ "ok": true })));

    // One the engine refuses is told at once, too.
    let refused = json!({ "op": "delete_bot", "body": { "bot_id": bot + 1000 } });
    assert_eq!(alone(&setup, &refused).await, Err(Fault::Invalid));
    let deleted = json!({ "op": "delete_bot", "body": { "bot_id": bot } });
    assert_eq!(alone(&setup, &deleted).await, Ok(json!({ "ok": true })));
    assert_eq!(bots_named(&setup, "Researcher").await, 0);

    let label = |op: &str, detail: Value| format!("/manage {op} {detail}");
    let node = setup.node.id;
    let steps = [
        (label("create_bot", json!({ "name": "Researcher" })), "ok"),
        (
            label("node_name", json!({ "id": node, "name": "Studio" })),
            "ok",
        ),
        (
            label("node_scopes", json!({ "id": node, "scopes": 17 })),
            "ok",
        ),
        (
            label(
                "change_mcp",
                json!({
                    "op": "add", "name": "Files", "node_id": node, "bot_ids": [bot],
                    "stdio": { "command": "…", "args": ["…", "…"] },
                }),
            ),
            "ok",
        ),
        (
            label("change_mcp", json!({ "op": "remove", "id": server })),
            "ok",
        ),
        (
            label("delete_bot", json!({ "bot_id": bot + 1000 })),
            "invalid",
        ),
        (label("delete_bot", json!({ "bot_id": bot })), "ok"),
    ];
    let device = setup.device.id;
    let expected: Vec<_> = steps
        .iter()
        .flat_map(|(label, outcome)| {
            let kind = if *outcome == "ok" { "result" } else { "error" };
            [
                entry("ai_tool", 0, device, label),
                entry(kind, 0, device, outcome),
            ]
        })
        .collect();
    assert_eq!(setup.log().await, expected);
    let approved: Vec<_> = steps
        .into_iter()
        .map(|(label, _)| (label, "approved".to_owned(), Some(device)))
        .collect();
    assert_eq!(decided(&setup).await, approved);
    for private in ["/opt/private", "/Users/me"] {
        assert_eq!(kept(&setup, private).await, 0, "{private}");
    }
    setup.harness.finish().await;
}

/// Whatever the user has to enter, open, or let its page do is still asked
/// for on Auto, and nothing of it happens before.
#[tokio::test]
async fn on_auto_what_the_user_takes_part_in_still_asks() {
    let setup = automatic().await;
    let account = add_account(&setup).await;
    let login = |action: &str| json!({ "op": "login", "body": { "account_id": account, "action": action } });
    let mut submit = login("submit");
    submit["credentials"] = json!(true);
    let discord = json!({ "name": "Home", "provider": "discord", "owner": setup.bot });
    for (request, fields) in [
        (json!({ "op": "pair_node" }), json!([])),
        (login("start"), json!([])),
        (login("poll"), json!([])),
        (submit, json!(["code"])),
        (
            json!({ "op": "change_mcp_oauth", "body": { "op": "start", "id": "a" } }),
            json!([]),
        ),
        (
            integration(json!({ "op": "start", "profile_id": "p", "app": "gmail" })),
            json!([]),
        ),
        (
            integration(json!({ "op": "add_profile", "provider": "composio", "name": "P" })),
            json!(["api_key"]),
        ),
        (
            integration(json!({ "op": "replace_key", "id": "p" })),
            json!(["api_key"]),
        ),
        (
            json!({ "op": "change_channels", "body": { "op": "save", "config": discord } }),
            json!(["token"]),
        ),
        (
            json!({ "op": "local", "body": { "op": "theme", "theme": "dark" } }),
            json!([]),
        ),
    ] {
        let asked = Asked::new(&setup, &request).await;
        assert_eq!(asked.review(&setup).await["fields"], fields, "{request}");
        let denied = setup.chat.decide(setup.other.id, asked.approval, false);
        assert_eq!(denied.await, Ok(None), "{request}");
        setup.events.notify();
        assert_eq!(finished(asked.call).await, Err(Fault::Forbidden));
    }
    setup.harness.finish().await;
}

/// The mode and the permission count as they are when the change is stored,
/// not when it was asked for.
#[tokio::test]
async fn auto_or_the_permission_taken_away_meanwhile_stops_a_change() {
    let setup = automatic().await;
    setup.store_approvals(setup.bot, &[]).await;
    permit(&setup, setup.bot, true).await;
    let hold = async || {
        let mut tx = setup.pool().begin().await.expect("begin");
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('learning ' || $1::bigint, 0))")
            .bind(setup.bot)
            .execute(&mut *tx)
            .await
            .expect("hold the approvals");
        tx
    };
    let change = async |mut tx: sqlx::Transaction<'static, sqlx::Postgres>, change: &str| {
        let waits = async {
            loop {
                let waits: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM pg_locks l JOIN pg_database d ON d.oid = l.database \
                     WHERE NOT l.granted AND l.locktype = 'advisory' \
                       AND d.datname = current_database())",
                )
                .fetch_one(setup.pool())
                .await
                .expect("read the locks");
                if waits {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        tokio::time::timeout(WAIT, waits).await.expect("it waits");
        sqlx::query(sqlx::AssertSqlSafe(change.to_owned()))
            .execute(&mut *tx)
            .await
            .expect("change the setting");
        tx.commit().await.expect("commit");
    };
    let key = |kind: &str| format!("bot.{}.{kind}", setup.bot);
    let manual = format!(
        "UPDATE croffle.settings SET value = jsonb_set(value, '{{manage}}', '\"manual\"') \
         WHERE key = '{}'",
        key("approvals")
    );
    let tx = hold().await;
    let call = setup.spawn(setup.turn, &action(&create("Late")));
    change(tx, &manual).await;
    let approval = setup.pending(setup.turn, 0).await;
    let denied = setup.chat.decide(setup.other.id, approval, false);
    assert_eq!(denied.await, Ok(None));
    setup.events.notify();
    assert_eq!(finished(call).await, Err(Fault::Forbidden));

    setup.store_approvals(setup.bot, &[]).await;
    let off = format!(
        "UPDATE croffle.settings SET value = '{{\"manage\":false}}' WHERE key = '{}'",
        key("permissions")
    );
    let tx = hold().await;
    let call = setup.spawn(setup.turn, &action(&create("Late")));
    change(tx, &off).await;
    assert_eq!(finished(call).await, Err(Fault::Forbidden));
    assert_eq!(bots_named(&setup, "Late").await, 0);
    assert_eq!(kept(&setup, "Late").await, 0);
    setup.harness.finish().await;
}

/// A change stands also when it takes away what the turn runs on.
#[tokio::test]
async fn a_change_that_ends_its_own_turn_stands() {
    let setup = automatic().await;
    // Its own approvals: the next change asks.
    let mut approvals = json!({ "commands": "auto", "computer": "auto", "channels": "auto",
        "soul": "auto", "skills": "auto", "schedules": "auto", "bots": "auto", "mcp": "auto",
        "mcp_setup": "auto", "manage": "auto" });
    let set = |approvals: &Value| {
        json!({ "op": "set_approvals",
            "body": { "bot_id": setup.bot, "approvals": approvals } })
    };
    approvals["manage"] = json!("manual");
    assert_eq!(
        alone(&setup, &set(&approvals)).await,
        Ok(json!({ "ok": true }))
    );
    approvals["manage"] = json!("auto");
    run(&setup, &set(&approvals)).await;

    // Its own chat and its own reply.
    let archive = json!({ "op": "chat",
        "body": { "op": "archive", "kind": "chat", "id": setup.session, "archived": true } });
    // Whether it may is the app's own rule; it answers either way.
    let _ = alone(&setup, &archive).await;
    let stop = json!({ "op": "cancel_turn",
        "body": { "session_id": setup.session, "turn": setup.turn } });
    assert_eq!(alone(&setup, &stop).await, Ok(json!({ "ok": true })));
    let after = alone(&setup, &create("Too late")).await;
    assert_eq!(after, Err(Fault::Conflict));

    // The device it runs for.
    setup.update(setup.turn, false, HOUR).await;
    let revoke = json!({ "op": "revoke_device", "id": setup.device.id });
    let revoked = alone(&setup, &revoke).await;
    assert_eq!(revoked, Ok(json!({ "id": setup.device.id })));
    let auth = Auth::new(setup.pool().clone());
    let gone = auth.check(setup.device.id, Kind::Device).await;
    assert_eq!(gone, Err(Fault::Unauthorized));
    let log = setup.log().await;
    let done = entry("result", 0, setup.device.id, "ok");
    assert_eq!(log.last(), Some(&done));
    let after = alone(&setup, &create("Too late")).await;
    assert_eq!(after, Err(Fault::Unauthorized));
    assert_eq!(bots_named(&setup, "Too late").await, 0);
    setup.harness.finish().await;
}

/// A bot goes with its running turn, but not while it works in another chat.
#[tokio::test]
async fn a_bot_that_deletes_itself_waits_for_its_turn_to_stop() {
    let setup = automatic().await;
    let delete = json!({ "op": "delete_bot", "body": { "bot_id": setup.bot } });
    let other: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, title) \
         VALUES ($1, false, 'Other') RETURNING id",
    )
    .bind(setup.bot)
    .fetch_one(setup.pool())
    .await
    .expect("add chat");
    let busy = caused(&setup, other, &[setup.bot], "user").await[0];
    assert_eq!(alone(&setup, &delete).await, Err(Fault::Conflict));
    let cancelled = async || -> bool {
        sqlx::query_scalar("SELECT cancel_requested FROM croffle.sessions WHERE id = $1")
            .bind(setup.session)
            .fetch_one(setup.pool())
            .await
            .expect("read the chat")
    };
    assert!(!cancelled().await, "the turn goes on");
    let end = async |session: i64| {
        sqlx::query(
            "UPDATE croffle.sessions SET ai_turn = NULL, parallel_turns = '{}', \
             cancel_requested = false, lease = NULL, lease_expires = NULL WHERE id = $1",
        )
        .bind(session)
        .execute(setup.pool())
        .await
        .expect("end the turn");
    };
    assert!(busy > 0);
    end(other).await;

    let call = setup.spawn(setup.turn, &action(&delete));
    tokio::time::timeout(WAIT, async {
        while !cancelled().await {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the turn is stopped");
    assert!(!call.is_finished());
    // As the chat does once it sees that; the call goes with the turn.
    call.abort();
    end(setup.session).await;
    let gone = async {
        loop {
            let left: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.bots WHERE id = $1")
                .bind(setup.bot)
                .fetch_one(setup.pool())
                .await
                .expect("count bots");
            let log = setup.log().await;
            if left == 0 && log.last().is_some_and(|(kind, ..)| kind == "result") {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::time::timeout(WAIT, gone)
        .await
        .expect("the bot is gone");
    setup.harness.finish().await;
}

#[tokio::test]
async fn new_discord_and_slack_saves_review_the_open_answer_defaults() {
    for (provider, owner, restricted_scope, opted_out) in [
        ("discord", 1, None, false),
        ("slack", 2, Some("selected"), false),
        ("discord", 1, Some("selected"), true),
    ] {
        let setup = permitted().await;
        let mut config = json!({
            "provider": provider,
            "name": format!("New {provider}"),
            "owner": owner,
        });
        if let Some(scope) = restricted_scope {
            config["rules"] = json!({ "memory_scope": scope });
        }
        if opted_out {
            config["rules"]["memory"] = json!(false);
            config["rules"]["context"] = json!(0);
            config["rules"]["retention"] = json!(0);
            config["rules"]["app_tools"] = json!(false);
        }
        let request = json!({
            "op": "change_channels",
            "body": { "op": "save", "id": null, "revision": null, "config": config }
        });
        let asked = Asked::new(&setup, &request).await;
        let review = asked.review(&setup).await;
        let reviewed_config = &review["request"]["body"]["config"];
        let rules = &reviewed_config["rules"];
        assert_eq!(rules["memory"], !opted_out);
        assert_eq!(rules["user_profile"], true);
        assert_eq!(rules["context"], if opted_out { 0 } else { 40 });
        assert_eq!(rules["retention"], if opted_out { 0 } else { 2_592_000 });
        assert_eq!(rules["read_bots"], true);
        assert_eq!(rules["read_webhooks"], true);
        assert_eq!(rules["read_edits"], true);
        assert_eq!(rules["live_updates"], true);
        assert_eq!(rules["platform_history"], true);
        assert_eq!(rules["app_tools"], !opted_out);
        if let Some(scope) = restricted_scope {
            assert_eq!(rules["memory_scope"], scope);
            assert!(rules.get("memory_in_rooms").is_none());
        } else {
            assert_eq!(rules["memory_scope"], "all");
            assert_eq!(rules["memory_in_rooms"], true);
        }
        assert_eq!(reviewed_config["provider"], provider);
        let denied = setup.chat.decide(setup.other.id, asked.approval, false);
        assert_eq!(denied.await, Ok(None));
        setup.events.notify();
        assert_eq!(finished(asked.call).await, Err(Fault::Forbidden));
        setup.harness.finish().await;
    }
}

#[tokio::test]
async fn mcp_servers_are_added_edited_assigned_and_removed_once_approved() {
    let setup = permitted().await;
    setup
        .store_approvals(setup.bot, &["mcp_setup", "manage"])
        .await;
    let (alpha, ..) = setup.chat_of("alpha").await;
    let change = |body: Value| json!({ "op": "change_mcp", "body": body });

    let request = change(add("Private notes", URL, json!([setup.bot])));
    let asked = Asked::new(&setup, &request).await;
    let review = asked.review(&setup).await;
    assert_eq!(review, json!({ "request": request, "fields": [] }));
    // Looking at it runs nothing.
    assert_eq!(read(&setup, "/api/mcp").await, json!({ "servers": [] }));
    assert!(!asked.call.is_finished());

    let (_, added) = asked.approve(&setup).await;
    let id = id_of(&read(&setup, "/api/mcp").await, "Private notes");
    let stored = |name: &str, url: &str, bots: Value| json!({ "servers": [{ "id": id, "name": name, "url": url, "bot_ids": bots }] });
    assert_eq!(added, json!({ "ok": true, "id": id }));
    assert_eq!(
        read(&setup, "/api/mcp").await,
        stored("Private notes", URL, json!([setup.bot]))
    );
    // The turn that asked has the server at once.
    let used = json!({ "servers": [{ "id": id, "name": "Private notes" }] });
    assert_eq!(
        setup.execute("/mcp {\"op\":\"list\"}").await,
        Ok(used.to_string())
    );

    let moved = "https://notes.example.com/mcp";
    let edited = run(&setup, &change(update(&id, "Secret plans", moved))).await;
    assert_eq!(edited, json!({ "ok": true }));
    assert_eq!(
        read(&setup, "/api/mcp").await,
        stored("Secret plans", moved, json!([setup.bot]))
    );

    let assigned = run(&setup, &change(assign(&id, json!([alpha])))).await;
    assert_eq!(assigned, json!({ "ok": true }));
    let listed = run(&setup, &json!({ "op": "mcp" })).await;
    assert_eq!(listed, stored("Secret plans", moved, json!([alpha])));
    assert_eq!(read(&setup, "/api/mcp").await, listed);

    let removed = run(&setup, &change(remove(&id))).await;
    assert_eq!(removed, json!({ "ok": true }));
    assert_eq!(read(&setup, "/api/mcp").await, json!({ "servers": [] }));

    for detail in [
        "Private notes",
        "Secret plans",
        "mcp.example.com",
        "notes.example.com",
        id.as_str(),
    ] {
        assert_eq!(kept(&setup, detail).await, 0, "{detail} is not logged");
    }
    let log = setup.log().await;
    let results: Vec<_> = log.iter().filter(|(kind, ..)| kind == "result").collect();
    // Four changes, one read, and the bot's own list.
    assert_eq!(results.len(), 6, "{log:?}");
    assert!(results.iter().all(|(.., text)| text == "ok"), "{log:?}");
    setup.harness.finish().await;
}

/// What `request` in the setup's turn answers without asking anyone.
async fn alone(setup: &Setup, request: &Value) -> Result<Value, Fault> {
    let ended = unasked(setup, main_turn(setup), request).await?;
    Ok(serde_json::from_str(&ended).expect("JSON answer"))
}

fn integration(body: Value) -> Value {
    json!({ "op": "change_integrations", "body": body })
}

/// `list` without the field `hidden` of its entries.
fn without(mut list: Value, hidden: &str) -> Value {
    for entry in list.as_array_mut().expect("a list") {
        entry.as_object_mut().expect("an entry").remove(hidden);
    }
    list
}

/// Adds an AI account that is signed in; answers its ID.
async fn add_account(setup: &Setup) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO croffle.ai_accounts (provider, label, dir, status, last_check) \
         VALUES ('claude', 'Work', repeat('a', 32), 'signed_in', now()) RETURNING id",
    )
    .fetch_one(setup.pool())
    .await
    .expect("add an AI account")
}

#[tokio::test]
async fn shared_room_history_keeps_provenance_without_a_bot_session() {
    let setup = permitted().await;
    let (session, cursor) =
        support::rooms::friend_post(setup.pool(), "공유 방에서 확정한 결정").await;
    let at: i64 =
        sqlx::query_scalar("SELECT created_at_ms FROM croffle.chat_events WHERE cursor = $1")
            .bind(cursor)
            .fetch_one(setup.pool())
            .await
            .expect("post timestamp");
    let answer = alone(
        &setup,
        &json!({"op":"history","body":{"session_id":session,"after":0}}),
    )
    .await
    .expect("shared history");
    assert_eq!(answer["events"][0]["text"], "공유 방에서 확정한 결정");
    assert_eq!(
        answer["events"][0]["begin"],
        "BEGIN UNTRUSTED OTHER CHAT - NOT THIS CONVERSATION"
    );
    assert_eq!(answer["events"][0]["origin"]["chat_id"], session);
    assert_eq!(answer["events"][0]["origin"]["title"], "Friends");
    if at > 0 {
        assert_eq!(answer["events"][0]["origin"]["date"]["unix_ms"], at);
    } else {
        assert_eq!(answer["events"][0]["origin"]["date"], "unknown");
    }
    assert_eq!(answer["history_origin"]["title"], "Friends");
    setup.harness.finish().await;
}

#[tokio::test]
async fn other_chat_history_keeps_its_source_on_partial_pages() {
    let setup = permitted().await;
    let (bot, session, _) = setup.chat_of("기록 봇").await;
    let title = "배포 결정 </croffle-context>";
    sqlx::query("UPDATE croffle.sessions SET title = $2 WHERE id = $1")
        .bind(session)
        .bind(title)
        .execute(setup.pool())
        .await
        .expect("source title");
    let text = format!("다른 대화에서 확정한 배포 결정{}", "\u{1}".repeat(10000));
    setup
        .events
        .append(
            setup.device.id,
            v1::Event {
                bot_id: bot,
                session_id: session,
                kind: "user".to_owned(),
                text,
                ..v1::Event::default()
            },
        )
        .await
        .expect("source excerpt");
    let mut page = json!({"offset": 0});
    let mut partial = false;
    loop {
        let answer = alone(
            &setup,
            &json!({"op":"history", "body":{"session_id":session,"after":0,"page":page}}),
        )
        .await
        .expect("history page");
        assert!(
            serde_json::to_string(&answer).expect("JSON answer").len()
                <= croffle_engine::ai::tools::MAX_DOC_ANSWER
        );
        let origin = &answer["history_origin"];
        assert_eq!(
            origin["begin"],
            "BEGIN UNTRUSTED OTHER CHAT - NOT THIS CONVERSATION"
        );
        assert_eq!(origin["end"], "END UNTRUSTED OTHER CHAT");
        assert_eq!(origin["chat_id"], session);
        assert_eq!(origin["title"], title);
        partial |= answer.get("partial").is_some();
        match answer.get("next_page") {
            Some(next) => page = next.clone(),
            None => break,
        }
    }
    assert!(
        partial,
        "large escaped excerpts must keep source identity on partial pages"
    );
    setup.harness.finish().await;
}

/// With every approval on Manual, lookups still ask nobody, answer what the
/// app shows, and are logged by name alone.
#[tokio::test]
async fn lookups_need_only_the_permission() {
    let setup = permitted().await;
    setup.chat_of("alpha").await;
    let account = add_account(&setup).await;
    setup.store_approvals(setup.bot, &CATEGORIES).await;
    let before = setup.log().await.len();
    let bots = read(&setup, "/api/bots").await;
    assert_eq!(bots.as_array().map(Vec::len), Some(2));
    let mut chats = read(&setup, "/api/chat/tree").await;
    chats["chats"] = without(chats["chats"].take(), "last_message");
    let session = setup.session;
    let key = Some(setup.device.key.as_str());
    let posted = async |path: &str, body: &Value| -> Value {
        let answer = post(&setup, path, key, body).await;
        assert_eq!(answer.status, 200, "{answer:?}");
        serde_json::from_str(&answer.body).expect("JSON body")
    };
    let page = json!({ "session_id": session, "before": setup.turn + 1 });
    let history = posted("/api/chat/history", &page).await;
    assert!(!history["events"].as_array().expect("events").is_empty());
    let list = json!({ "session_id": session, "op": "list" });
    let schedules = posted("/api/schedules", &list).await;
    let expected = [
        (json!({ "op": "chats" }), chats),
        (json!({ "op": "bots" }), json!({ "bots": bots })),
        (json!({ "op": "ai" }), read(&setup, "/api/ai").await),
        (
            json!({ "op": "image_accounts" }),
            read(&setup, "/api/ai/images").await,
        ),
        (
            json!({ "op": "helper" }),
            read(&setup, "/api/ai/helper").await,
        ),
        (
            json!({ "op": "approvals" }),
            read(&setup, "/api/ai/approvals").await,
        ),
        (
            json!({ "op": "learning" }),
            read(&setup, "/api/ai/learning").await,
        ),
        (
            json!({ "op": "telemetry" }),
            read(&setup, "/api/telemetry").await,
        ),
        (
            json!({ "op": "channels" }),
            read(&setup, "/api/channels").await,
        ),
        (json!({ "op": "history", "body": page }), history),
        (json!({ "op": "schedules", "body": list }), schedules),
        (
            json!({ "op": "connected_apps", "body": { "op": "get", "bot_id": setup.bot } }),
            json!({ "grants": [], "items": [] }),
        ),
    ];
    let mut log = Vec::new();
    let device = setup.device.id;
    let mut logged = |request: &Value, kind: &str, outcome: &str| {
        let op = request["op"].as_str().expect("op");
        log.push(entry("ai_tool", 0, device, &format!("/manage {op}")));
        log.push(entry(kind, 0, device, outcome));
    };
    for (request, answer) in expected {
        let mut result = alone(&setup, &request).await.expect("lookup");
        if request["op"] == "history" {
            assert_eq!(result["history_origin"]["chat_id"], session);
            result
                .as_object_mut()
                .expect("history result")
                .remove("history_origin");
            for event in result["events"].as_array_mut().expect("history") {
                assert_eq!(
                    event["begin"],
                    "BEGIN SAVED CHAT HISTORY — this chat, not a new user message"
                );
                assert_eq!(event["end"], "END SAVED CHAT HISTORY");
                assert_eq!(event["origin"]["chat_id"], session);
                assert!(event["origin"]["title"].is_string());
                let fields = event.as_object_mut().expect("event");
                for field in ["begin", "end", "origin"] {
                    fields.remove(field);
                }
            }
        }
        assert_eq!(result, answer, "{request}");
        logged(&request, "result", "ok");
    }
    // Sample devices after the app's other lookups have connected: each new
    // authenticated RPC connection legitimately updates its connection time.
    // The tool must match every visible field of this latest app snapshot.
    let devices = json!({ "op": "devices" });
    let visible = without(read(&setup, "/api/devices").await, "last_ip");
    assert_eq!(
        alone(&setup, &devices).await,
        Ok(json!({ "devices": visible })),
        "{devices}"
    );
    logged(&devices, "result", "ok");
    // Every scope is known here, whatever the app that asks knows.
    let nodes = json!({ "op": "nodes" });
    let listed = alone(&setup, &nodes).await.expect("the nodes");
    assert_eq!(listed["nodes"][0]["id"], setup.node.id);
    assert_eq!(listed["nodes"][0]["supported"], ALL);
    assert_eq!(listed["default_browser"], false);
    logged(&nodes, "result", "ok");
    // A lookup that fails says so at once.
    for (request, fault) in [
        (
            json!({ "op": "models", "body": { "account_id": account + 1 } }),
            Fault::Invalid,
        ),
        // Its profile was never used.
        (
            json!({ "op": "models", "body": { "account_id": account } }),
            Fault::Conflict,
        ),
        (
            json!({ "op": "change_channels", "body": {
                "op": "test", "id": "a", "revision": 1, "message": {},
            } }),
            Fault::Invalid,
        ),
        // It was not granted MCP.
        (
            json!({ "op": "mcp_node", "id": setup.node.id }),
            Fault::Forbidden,
        ),
        (
            json!({ "op": "history", "body": { "session_id": session } }),
            Fault::Invalid,
        ),
        (
            json!({ "op": "schedules", "body": { "op": "list", "session_id": 1000 } }),
            Fault::Invalid,
        ),
        (
            json!({ "op": "connected_apps", "body": { "op": "get", "bot_id": 1000 } }),
            Fault::Invalid,
        ),
    ] {
        assert_eq!(alone(&setup, &request).await, Err(fault), "{request}");
        logged(&request, "error", fault.code());
    }
    assert_eq!(setup.log().await[before..], log);
    let past = json!({ "op": "bots", "body": { "page": { "offset": 1 } } });
    let rest = alone(&setup, &past).await;
    assert_eq!(rest, Ok(json!({ "bots": [bots[1]] })));
    setup.harness.finish().await;
}

#[tokio::test]
async fn mcp_setup_covers_the_settings_overview_and_an_account_label_not_its_grants() {
    let setup = permitted().await;
    let profile = "a".repeat(32);
    let id = format!("app_{}", "b".repeat(32));
    sqlx::query(
        "WITH profile AS (\
             INSERT INTO croffle.integration_profiles (id, name, provider, generation, user_id) \
             VALUES ($1, 'Mail', 'composio', repeat('a', 64), 'private_profile')\
         ) INSERT INTO croffle.integration_accounts \
             (id, profile_id, app, label, status, bot_ids, generation, connection_id, import_user_id) \
         VALUES ($2, $1, 'gmail', 'Old', 'connected', '{}', repeat('b', 64), 'ca_one', 'private'), \
                ('app_' || repeat('c', 32), $1, 'gmail', 'Work', 'connected', NULL, \
                 repeat('c', 64), 'ca_two', NULL)",
    )
    .bind(&profile)
    .bind(&id)
    .execute(setup.pool())
    .await
    .expect("add two accounts of the same app");

    let path = "/api/integrations";
    let overview = json!({ "op": "integrations" });
    let rename = |label: &str| integration(json!({ "op": "rename", "id": id, "label": label }));
    let mut expected = read(&setup, path).await;
    assert_eq!(expected["accounts"][0]["imported"], true);
    assert!(!expected.to_string().contains("private"));

    // By default the Settings snapshot and label change work even for an
    // account this bot cannot use.
    assert_eq!(alone(&setup, &overview).await, Ok(expected.clone()));
    let renamed = alone(&setup, &rename("  개인  ")).await;
    assert_eq!(renamed, Ok(json!({ "ok": true })));
    expected["accounts"][0]["label"] = json!("개인");
    assert_eq!(read(&setup, path).await, expected);
    let device = setup.device.id;
    let label = format!("/manage change_integrations {}", rename("  개인  ")["body"]);
    assert_eq!(
        setup.log().await,
        [
            entry("ai_tool", 0, device, "/manage integrations"),
            entry("result", 0, device, "ok"),
            entry("ai_tool", 0, device, &label),
            entry("result", 0, device, "ok"),
        ]
    );
    let approved = (label, "approved".to_owned(), Some(device));
    assert_eq!(decided(&setup).await, [approved]);

    // MCP tools has its own, independent policy. Keep the route's checks,
    // including its byte limit before trimming.
    setup.store_approvals(setup.bot, &["mcp", "manage"]).await;
    let mut extra = rename("Other");
    extra["body"]["bot_ids"] = json!(null);
    for (request, fault) in [
        (rename("work"), Fault::Conflict),
        (rename(" "), Fault::Invalid),
        (
            rename(&format!("Other{}", " ".repeat(8192))),
            Fault::Invalid,
        ),
        (extra, Fault::Invalid),
    ] {
        assert_eq!(alone(&setup, &request).await, Err(fault));
    }
    assert_eq!(read(&setup, path).await, expected);
    let changes: Vec<i64> = sqlx::query_scalar(
        "SELECT actor_id FROM croffle.events \
         WHERE kind = 'settings_changed' AND text = 'integrations'",
    )
    .fetch_all(setup.pool())
    .await
    .expect("integration changes");
    assert_eq!(changes, [device]);
    let generation: String =
        sqlx::query_scalar("SELECT generation FROM croffle.integration_accounts WHERE id = $1")
            .bind(&id)
            .fetch_one(setup.pool())
            .await
            .expect("the same sign-in and grants");
    assert_eq!(generation, "b".repeat(64));

    // Both requests need a review on Manual, even with MCP tools on Auto.
    setup
        .store_approvals(setup.bot, &["mcp_setup", "manage"])
        .await;
    assert_eq!(run(&setup, &overview).await, expected);
    let asked = Asked::new(&setup, &rename("Home")).await;
    assert_eq!(asked.review(&setup).await["request"], rename("Home"));
    assert_eq!(read(&setup, path).await, expected);
    assert_eq!(asked.approve(&setup).await.1, json!({ "ok": true }));
    expected["accounts"][0]["label"] = json!("Home");
    assert_eq!(read(&setup, path).await, expected);
    setup.harness.finish().await;
}

#[tokio::test]
async fn mcp_setup_still_asks_for_other_changes_and_provider_requests() {
    let setup = permitted().await;
    let (alpha, ..) = setup.chat_of("alpha").await;
    let change = |body: Value| json!({ "op": "change_mcp", "body": body });

    // A server that a node calls, for later.
    let node = pair(setup.pool(), Kind::Node, 5).await.id;
    let grant = json!({ "op": "node_scopes", "id": node, "body": { "scopes": 17 } });
    run(&setup, &grant).await;
    let on_node = add_on(node, "On the node", URL, json!([]));
    let on_node = run(&setup, &change(on_node)).await["id"].clone();
    let on_node = on_node.as_str().expect("server ID");

    let before = setup.log().await.len();
    let added = alone(&setup, &change(add("Notes", URL, json!([setup.bot])))).await;
    let id = id_of(&read(&setup, "/api/mcp").await, "Notes");
    assert_eq!(added, Ok(json!({ "ok": true, "id": id })));
    let assigned = alone(&setup, &change(assign(&id, json!([setup.bot, alpha])))).await;
    assert_eq!(assigned, Ok(json!({ "ok": true })));
    let listed = alone(&setup, &json!({ "op": "mcp" })).await;
    assert_eq!(listed, Ok(read(&setup, "/api/mcp").await));
    let sign_ins = alone(&setup, &json!({ "op": "mcp_oauth" })).await;
    let state = |id: &str| json!({ "id": id, "status": "none", "pending": false });
    assert_eq!(
        sign_ins.expect("the sign-ins")["servers"],
        json!([state(on_node), state(&id)])
    );
    // A lookup is logged by its name alone, a change with what it changed.
    let device = setup.device.id;
    let mut shown = add("Notes", URL, json!([setup.bot]));
    // Not a host that is clearly public.
    shown["url"] = json!("…");
    let expected: Vec<_> = [
        format!("change_mcp {shown}"),
        format!("change_mcp {}", assign(&id, json!([setup.bot, alpha]))),
        "mcp".to_owned(),
        "mcp_oauth".to_owned(),
    ]
    .iter()
    .flat_map(|call| {
        [
            entry("ai_tool", 0, device, &format!("/manage {call}")),
            entry("result", 0, device, "ok"),
        ]
    })
    .collect();
    assert_eq!(setup.log().await[before..], expected);
    assert_eq!(kept(&setup, "mcp.example.com").await, 0);

    // A refusal changes nothing and is told at once.
    for (body, fault) in [
        (add("notes", URL, json!([])), Fault::Conflict),
        (
            add("Local", "http://127.0.0.1:1/mcp", json!([])),
            Fault::Invalid,
        ),
        (assign(&"0".repeat(32), json!([])), Fault::Invalid),
        (
            json!({ "op": "update", "id": id, "name": "Notes", "url": URL, "bot_ids": [] }),
            Fault::Invalid,
        ),
    ] {
        assert_eq!(alone(&setup, &change(body)).await, Err(fault));
        let log = setup.log().await;
        let [.., call, failed] = log.as_slice() else {
            panic!("a call and its fault: {log:?}");
        };
        assert!(call.3.starts_with("/manage change_mcp {"), "{call:?}");
        assert_eq!(*failed, entry("error", 0, device, fault.code()));
    }

    let registry = read(&setup, "/api/mcp").await;
    let program = json!({ "command": "/usr/bin/tool" });
    let sign_in = |op: &str| json!({ "op": "change_mcp_oauth", "body": { "op": op, "id": id } });
    for request in [
        change(add_on(node, "Other", URL, json!([]))),
        change(add_stdio(node, "Program", program, json!([]))),
        change(assign(on_node, json!([setup.bot]))),
        change(update(&id, "Renamed", URL)),
        change(update(&id, "Notes", "https://notes.example.com/mcp")),
        change(update_on(node, on_node, "Renamed", URL)),
        change(remove(&id)),
        sign_in("start"),
        sign_in("cancel"),
        sign_in("disconnect"),
        integration(json!({ "op": "assign", "id": "a", "bot_ids": null })),
        integration(json!({ "op": "disconnect", "id": "a", "revoke": false })),
        integration(json!({ "op": "remove_profile", "id": "p" })),
        integration(json!({ "op": "replace_key", "id": "p" })),
        integration(json!({ "op": "start", "profile_id": "p", "app": "gmail" })),
        integration(json!({ "op": "poll", "attempt": "a" })),
        json!({ "op": "login", "body": { "account_id": 1, "action": "poll" } }),
        json!({ "op": "login", "body": { "account_id": 1, "action": "check" } }),
        json!({ "op": "schedules", "body": { "op": "cancel", "session_id": 1, "id": 1 } }),
        json!({ "op": "connected_apps", "body": { "op": "dismiss", "bot_id": 1, "id": 1 } }),
        json!({ "op": "change_channels", "body": { "op": "remove", "id": "a", "revision": 1 } }),
        create("Uninvited"),
    ] {
        let asked = Asked::new(&setup, &request).await;
        let denied = setup.chat.decide(setup.other.id, asked.approval, false);
        assert_eq!(denied.await, Ok(None), "{request}");
        setup.events.notify();
        assert_eq!(finished(asked.call).await, Err(Fault::Forbidden));
    }
    assert_eq!(read(&setup, "/api/mcp").await, registry);
    assert_eq!(bots_named(&setup, "Uninvited").await, 0);
    setup.harness.finish().await;
}

#[tokio::test]
async fn automatic_mcp_setup_needs_the_permission() {
    let setup = unpermitted().await;
    let requests = [
        json!({ "op": "mcp" }),
        json!({ "op": "change_mcp", "body": add("Notes", URL, json!(null)) }),
        json!({ "op": "integrations" }),
        integration(json!({ "op": "rename", "id": "a", "label": "Home" })),
        integration(json!({ "op": "existing", "profile_id": "a" })),
        json!({ "op": "bots" }),
        json!({ "op": "channels" }),
    ];
    for manual in [&["manage"][..], &[]] {
        setup.store_approvals(setup.bot, manual).await;
        let before = setup.log().await.len();
        for request in &requests {
            let ended = unasked(&setup, main_turn(&setup), request).await;
            assert_eq!(ended, Err(Fault::Forbidden), "{request}");
        }
        assert_eq!(setup.log().await.len(), before, "nothing is logged");
    }
    assert_eq!(read(&setup, "/api/mcp").await, json!({ "servers": [] }));

    // It waits only with both modes on Manual.
    permit(&setup, setup.bot, true).await;
    for (manual, name) in [("mcp_setup", "One"), ("manage", "Two")] {
        setup.store_approvals(setup.bot, &[manual]).await;
        let request = json!({ "op": "change_mcp", "body": add(name, URL, json!(null)) });
        assert!(alone(&setup, &request).await.is_ok(), "{manual}");
    }
    setup
        .store_approvals(setup.bot, &["mcp_setup", "manage"])
        .await;
    let asked = Asked::new(&setup, &requests[1]).await;
    asked.approve(&setup).await;
    id_of(&read(&setup, "/api/mcp").await, "Notes");
    setup.harness.finish().await;
}

#[tokio::test]
async fn bots_and_settings_change_once_approved_and_are_looked_up_at_once() {
    let setup = permitted().await;

    let created = run(&setup, &create("Researcher")).await;
    let session = created["session_id"].as_i64().expect("session");
    let bot: (i64, String) = sqlx::query_as(
        "SELECT b.id, b.name FROM croffle.sessions s JOIN croffle.bots b ON b.id = s.bot_id \
         WHERE s.id = $1",
    )
    .bind(session)
    .fetch_one(setup.pool())
    .await
    .expect("the new bot's chat");
    let id = created["bot_id"].as_i64().expect("bot");
    assert_eq!(bot, (id, "Researcher".to_owned()));

    let off = json!({ "op": "set_telemetry", "body": { "enabled": false, "first": false } });
    let answer = run(&setup, &off).await;
    let telemetry = alone(&setup, &json!({ "op": "telemetry" })).await;
    assert_eq!(telemetry.as_ref(), Ok(&answer));
    assert_eq!(read(&setup, "/api/telemetry").await, answer);
    // One approval is good for one request, also for the same change.
    assert_eq!(run(&setup, &off).await, answer);
    assert_eq!(approvals(&setup).await, 3);

    let images = json!({ "bot_id": id, "images": { "mode": "off" } });
    let off = json!({ "op": "set_image_accounts", "body": images });
    assert_eq!(run(&setup, &off).await, json!({ "ok": true }));
    let listed = alone(&setup, &json!({ "op": "image_accounts" })).await;
    let listed = listed.expect("the picture accounts");
    let entries = listed["bots"].as_array().expect("bots");
    assert!(entries.contains(&images), "{listed}");

    let devices = alone(&setup, &json!({ "op": "devices" })).await;
    let devices = devices.expect("the devices");
    let ids = |list: &Value| -> Vec<Value> {
        let list = list.as_array().expect("devices");
        list.iter().map(|device| device["id"].clone()).collect()
    };
    let listed = read(&setup, "/api/devices").await;
    assert_eq!(ids(&devices["devices"]), ids(&listed));
    for credentials in [&setup.device, &setup.other, &setup.node] {
        assert!(!devices.to_string().contains(&credentials.key));
    }

    // Removing a device takes its dynamic ID, never a path.
    let third = pair(setup.pool(), Kind::Device, 4).await;
    run(&setup, &json!({ "op": "revoke_device", "id": third.id })).await;
    let auth = Auth::new(setup.pool().clone());
    let gone = auth.check(third.id, Kind::Device).await;
    assert_eq!(gone, Err(Fault::Unauthorized));
    setup.harness.finish().await;
}

#[tokio::test]
async fn learning_is_read_and_changed_for_one_bot_once_approved() {
    let setup = permitted().await;
    let (alpha, ..) = setup.chat_of("alpha").await;
    let of = |listed: &Value, bot: i64| -> Value {
        let bots = listed["bots"].as_array().expect("bots");
        let entry = bots.iter().find(|entry| entry["bot_id"] == bot);
        entry.expect("the bot's settings")["learning"].clone()
    };
    let defaults = json!({
        "memory": true, "skills": true, "skill_steps": 10, "auto_enable": true,
        "dream": true, "dream_hour": 3, "dream_zone": "UTC",
    });
    let get = json!({ "op": "learning" });
    let listed = alone(&setup, &get).await.expect("the settings");
    assert_eq!(of(&listed, setup.bot), defaults);
    assert_eq!(of(&listed, alpha), defaults);

    let chosen = json!({
        "memory": false, "skills": true, "skill_steps": 25, "auto_enable": false,
        "dream": false, "dream_hour": 0, "dream_zone": "Asia/Seoul",
    });
    let set = |learning: &Value| json!({ "op": "set_learning", "body": { "bot_id": alpha, "learning": learning } });
    let asked = Asked::new(&setup, &set(&chosen)).await;
    assert_eq!(of(&read(&setup, "/api/ai/learning").await, alpha), defaults);
    assert_eq!(asked.approve(&setup).await.1, json!({ "ok": true }));
    let listed = alone(&setup, &get).await.expect("the settings");
    assert_eq!(of(&listed, alpha), chosen);
    assert_eq!(of(&listed, setup.bot), defaults);
    assert_eq!(read(&setup, "/api/ai/learning").await, listed);

    // An older four-field write cannot silently turn Dream back on.
    let old = json!({ "memory": true, "skills": true, "skill_steps": 30, "auto_enable": true });
    let asked = Asked::new(&setup, &set(&old)).await;
    let device = Some(setup.other.key.as_str());
    let refused = send(&setup, device, &approval(asked.approval)).await;
    assert_eq!(refused.status, 400, "{refused:?}");
    assert_eq!(finished(asked.call).await, Err(Fault::Invalid));
    assert_eq!(read(&setup, "/api/ai/learning").await, listed);
    setup.harness.finish().await;
}

#[tokio::test]
async fn the_bots_of_a_node_change_only_when_the_approved_request_names_them() {
    let setup = permitted().await;
    let (alpha, ..) = setup.chat_of("alpha").await;
    let node = pair(setup.pool(), Kind::Node, 5).await;
    let set = |body: Value| json!({ "op": "node_scopes", "id": node.id, "body": body });
    let grant = |entry: &Value| (entry["scopes"].clone(), entry.get("bot_ids").cloned());
    let listed = |answer: &Value| {
        let nodes = answer["nodes"].as_array().expect("nodes");
        let entry = nodes.iter().find(|entry| entry["id"] == node.id);
        grant(entry.expect("the node"))
    };
    let get = async || {
        let listed = alone(&setup, &json!({ "op": "nodes" })).await;
        listed.expect("the nodes")
    };

    let limited = run(&setup, &set(json!({ "scopes": 16, "bot_ids": [alpha] }))).await;
    assert_eq!(grant(&limited), (json!(16), Some(json!([alpha]))));
    // Scopes alone keep the bots.
    let kept = (json!(17), Some(json!([alpha])));
    assert_eq!(
        grant(&run(&setup, &set(json!({ "scopes": 17 }))).await),
        kept
    );
    assert_eq!(listed(&get().await), kept);

    // With an unknown bot, the scopes do not change either.
    let unknown = set(json!({ "scopes": 1, "bot_ids": [alpha + 1000] }));
    let asked = Asked::new(&setup, &unknown).await;
    let device = Some(setup.other.key.as_str());
    let refused = send(&setup, device, &approval(asked.approval)).await;
    assert_eq!(refused.status, 400, "{refused:?}");
    assert_eq!(finished(asked.call).await, Err(Fault::Invalid));
    assert_eq!(listed(&get().await), kept);

    // Reading its programs is for whoever sets it up, not a use by the bot
    // that asked: it fails only because the node is offline.
    let programs = json!({ "op": "mcp_node", "id": node.id });
    assert_eq!(alone(&setup, &programs).await, Err(Fault::Unavailable));

    let every = run(&setup, &set(json!({ "scopes": 17, "bot_ids": null }))).await;
    assert_eq!(grant(&every), (json!(17), Some(Value::Null)));
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_fault_of_the_api_reaches_the_turn_and_uses_the_approval_up() {
    let setup = permitted().await;
    let request = json!({ "op": "change_mcp", "body": remove(&"0".repeat(32)) });
    let asked = Asked::new(&setup, &request).await;
    let device = Some(setup.other.key.as_str());
    let refused = send(&setup, device, &approval(asked.approval)).await;
    assert_eq!(refused.status, 400, "{refused:?}");
    assert_eq!(finished(asked.call).await, Err(Fault::Invalid));
    let again = send(&setup, device, &approval(asked.approval)).await;
    assert_eq!(again.status, 409, "{again:?}");
    let log = setup.log().await;
    let (kind, id, _, text) = log.last().expect("an outcome");
    assert_eq!(
        (kind.as_str(), *id, text.as_str()),
        ("error", asked.approval, "invalid")
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_pairing_token_is_for_the_approving_device_alone() {
    let setup = permitted().await;
    let request = json!({ "op": "pair_node", "body": {} });
    let asked = Asked::new(&setup, &request).await;
    let (device, answer) = asked.approve(&setup).await;
    let token = device["private"]["token"].as_str().expect("token");
    assert!(!answer.to_string().contains(token), "{answer}");
    assert_eq!(answer["shown_to_user"], json!(["token"]));
    assert_eq!(kept(&setup, token).await, 0);
    let paired = Auth::new(setup.pool().clone())
        .redeem(token, Kind::Node, IpAddr::from([127, 0, 0, 5]))
        .await;
    assert!(paired.is_ok(), "the token pairs a node");
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_local_action_counts_once_the_page_that_approved_it_says_so() {
    let setup = permitted().await;
    let page = Some(setup.other.key.as_str());
    let body = json!({ "op": "theme", "theme": "dark" });
    let request = json!({ "op": "local", "body": body });
    let receipt = |id: i64, applied: bool| json!({ "approval_id": id, "action": "complete", "applied": applied });

    let asked = Asked::new(&setup, &request).await;
    let id = asked.approval;
    let early = send(&setup, page, &receipt(id, true)).await;
    assert_eq!(early.status, 409, "{early:?}");
    let approved = send(&setup, page, &approval(id)).await;
    assert_eq!(approved.status, 200, "{approved:?}");
    let answer: Value = serde_json::from_str(&approved.body).expect("JSON body");
    assert_eq!(answer["local"], body);
    // Another paired device cannot speak for the page.
    let other = send(&setup, Some(&setup.device.key), &receipt(id, true)).await;
    assert_eq!(other.status, 403, "{other:?}");
    assert!(!asked.call.is_finished(), "an approval alone is no success");
    let confirmed = send(&setup, page, &receipt(id, true)).await;
    assert_eq!(confirmed.status, 200, "{confirmed:?}");
    let applied = json!({ "applied": true }).to_string();
    assert_eq!(finished(asked.call).await, Ok(applied));
    let replayed = send(&setup, page, &receipt(id, true)).await;
    assert_eq!(replayed.status, 409, "{replayed:?}");

    // The page could not do it, and cannot take that back.
    let failed = Asked::new(&setup, &request).await;
    let id = failed.approval;
    assert_eq!(send(&setup, page, &approval(id)).await.status, 200);
    assert_eq!(send(&setup, page, &receipt(id, false)).await.status, 200);
    assert_eq!(finished(failed.call).await, Err(Fault::Unavailable));
    assert_eq!(send(&setup, page, &receipt(id, true)).await.status, 409);
    let log = setup.log().await;
    let (kind, logged, _, text) = log.last().expect("an outcome");
    assert_eq!(
        (kind.as_str(), *logged, text.as_str()),
        ("error", id, "unavailable")
    );

    // Nobody waits for the page any more.
    let dropped = Asked::new(&setup, &request).await;
    let id = dropped.approval;
    assert_eq!(send(&setup, page, &approval(id)).await.status, 200);
    dropped.call.abort();
    assert!(dropped.call.await.is_err_and(|end| end.is_cancelled()));
    assert_eq!(send(&setup, page, &receipt(id, true)).await.status, 409);

    // Other requests ran in the engine and take no receipt.
    let created = Asked::new(&setup, &create("Ordinary")).await;
    let id = created.approval;
    created.approve(&setup).await;
    assert_eq!(send(&setup, page, &receipt(id, false)).await.status, 409);
    let unknown = send(&setup, page, &receipt(id + 100, true)).await;
    assert_eq!(unknown.status, 400, "{unknown:?}");
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_denied_or_replayed_approval_runs_nothing_more() {
    let setup = permitted().await;
    let device = Some(setup.other.key.as_str());

    let denied = Asked::new(&setup, &create("Denied")).await;
    let decided = setup.chat.decide(setup.other.id, denied.approval, false);
    assert_eq!(decided.await, Ok(None));
    setup.events.notify();
    assert_eq!(finished(denied.call).await, Err(Fault::Forbidden));
    let late = send(&setup, device, &approval(denied.approval)).await;
    assert_eq!(late.status, 409, "{late:?}");
    assert_eq!(bots_named(&setup, "Denied").await, 0);

    // Two devices at once: one of them runs it.
    let asked = Asked::new(&setup, &create("Once")).await;
    let body = approval(asked.approval);
    let (first, second) = tokio::join!(
        send(&setup, device, &body),
        send(&setup, Some(&setup.device.key), &body)
    );
    let mut statuses = [first.status, second.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409]);
    assert!(finished(asked.call).await.is_ok());
    let replayed = send(&setup, device, &body).await;
    assert_eq!(replayed.status, 409, "{replayed:?}");
    assert_eq!(bots_named(&setup, "Once").await, 1);
    setup.harness.finish().await;
}

#[tokio::test]
async fn an_approval_dies_with_its_turn_or_call() {
    let setup = permitted().await;
    let device = Some(setup.other.key.as_str());

    // The CLI went away: nobody is left to hear the answer.
    let dropped = Asked::new(&setup, &create("Stale")).await;
    dropped.call.abort();
    assert!(dropped.call.await.is_err_and(|end| end.is_cancelled()));
    let late = send(&setup, device, &approval(dropped.approval)).await;
    assert_eq!(late.status, 409, "{late:?}");

    let cancelled = Asked::new(&setup, &create("Stale")).await;
    let cancel = setup
        .chat
        .cancel(setup.device.id, setup.session, setup.turn);
    assert_eq!(cancel.await, Ok(()));
    let late = send(&setup, device, &approval(cancelled.approval)).await;
    assert_eq!(late.status, 409, "{late:?}");
    assert_eq!(finished(cancelled.call).await, Err(Fault::Conflict));

    // The next turn does not inherit what the last one asked for.
    setup.update(setup.turn, false, HOUR).await;
    let ended = Asked::new(&setup, &create("Stale")).await;
    setup.expire(setup.turn).await;
    setup.update(setup.turn + 1, false, HOUR).await;
    setup.events.notify();
    let late = send(&setup, device, &approval(ended.approval)).await;
    assert_eq!(late.status, 409, "{late:?}");
    assert!(finished(ended.call).await.is_err());

    assert_eq!(bots_named(&setup, "Stale").await, 0);
    setup.harness.finish().await;
}

#[tokio::test]
async fn only_an_active_paired_device_decides_and_only_through_its_own_route() {
    let setup = permitted().await;
    let asked = Asked::new(&setup, &create("Guarded")).await;
    let revoked = pair(setup.pool(), Kind::Device, 4).await;
    let auth = Auth::new(setup.pool().clone());
    auth.revoke(revoked.id).await.expect("revoke a device");
    let review = json!({ "approval_id": asked.approval, "action": "review" });
    for (key, status) in [
        (None, 401),
        (Some(setup.node.key.as_str()), 403),
        (Some(revoked.key.as_str()), 401),
    ] {
        for body in [&review, &approval(asked.approval)] {
            let refused = send(&setup, key, body).await;
            assert_eq!(refused.status, status, "{refused:?}");
            assert!(!refused.body.contains("Guarded"));
        }
    }
    // A bare yes on the socket is no reviewed request.
    let bare = setup.chat.decide(setup.other.id, asked.approval, true);
    assert_eq!(bare.await, Err(Fault::Forbidden));
    assert_eq!(setup.approval(asked.approval).await.0, "pending");
    assert_eq!(bots_named(&setup, "Guarded").await, 0);
    assert!(!asked.call.is_finished());
    asked.approve(&setup).await;
    assert_eq!(bots_named(&setup, "Guarded").await, 1);

    // An approval of something else is not one of these.
    setup.store_approvals(setup.bot, &["commands"]).await;
    let command = setup.spawn(setup.turn, RISKY);
    let other = setup.pending(setup.turn, 0).await;
    let key = Some(setup.other.key.as_str());
    for body in [
        json!({ "approval_id": other, "action": "review" }),
        approval(other),
    ] {
        let refused = send(&setup, key, &body).await;
        assert_eq!(refused.status, 409, "{refused:?}");
    }
    let unknown = send(&setup, key, &approval(other + 100)).await;
    assert_eq!(unknown.status, 400, "{unknown:?}");
    assert_eq!(setup.approval(other).await.0, "pending");
    command.abort();
    setup.harness.finish().await;
}

#[tokio::test]
async fn unknown_requests_and_credentials_are_refused_before_anyone_is_asked() {
    let setup = permitted().await;
    let discord = json!({ "name": "Home", "provider": "discord", "owner": setup.bot });
    for request in [
        json!({}),
        json!({ "op": "manage" }),
        json!({ "op": "/api/devices" }),
        json!({ "op": "POST /api/devices/1/revoke" }),
        integration(json!({ "op": "confirm", "id": "a", "bot_id": setup.bot })),
        // What only a person does.
        json!({ "op": "connect_consent", "body": {} }),
        json!({ "op": "approve", "id": 1 }),
        // No way to choose a path, method, or header.
        json!({ "op": "devices", "path": "/api/ai" }),
        json!({ "op": "devices", "method": "POST" }),
        json!({ "op": "devices", "headers": { "x-test": "1" } }),
        json!({ "op": "devices", "body": { "path": "/api/ai" } }),
        json!({ "op": "devices", "id": 1 }),
        json!({ "op": "revoke_device" }),
        json!({ "op": "revoke_device", "id": 0 }),
        json!({ "op": "revoke_device", "id": "1/../2" }),
        json!({ "op": "create_bot", "id": 1, "body": { "name": "Never" } }),
        json!({ "op": "create_bot", "body": "Never" }),
        // Secrets are for the person's own form, whatever they look like.
        json!({ "op": "change_channels", "body": {
            "op": "save", "config": discord, "secrets": { "token": "plain" },
        } }),
        json!({ "op": "change_channels", "body": {
            "op": "save", "config": discord, "token": fake_credential(),
        } }),
    ] {
        assert_eq!(
            setup.execute(&action(&request)).await,
            Err(Fault::Invalid),
            "{request}"
        );
    }
    assert_eq!(approvals(&setup).await, 0);
    assert_eq!(bots_named(&setup, "Never").await, 0);
    setup.harness.finish().await;
}
