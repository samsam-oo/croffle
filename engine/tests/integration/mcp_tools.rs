//! `/mcp` of AI turns: `list` answers only the remote MCP servers assigned
//! to the turn's bot (every bot's, its own selection, never another bot's
//! or a disabled one), following assignments and removals at once and
//! covering bots created later; `tools` and `call` name only such servers
//! and strict requests, refused before any approval or network access; a
//! call waits for an approval under the bot's commands mode that shows the
//! exact server, tool, and arguments, and a denied call sends nothing. A
//! non-lead member of a group chat uses its own servers and approvals.
//! Real traffic runs against a loopback mock that the operator lists in
//! `CROFFLE_MCP_ENDPOINTS`, set only for a child process of this test
//! binary, since the engine reads that list once per process. Nested in
//! [`super`] for its [`Setup`].

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use croffle_proto::MAX_CHAT_TEXT_BYTES;

use super::*;
use crate::mcp::{add, assign, changed, id_of, remove};

/// The operator's allow list of private MCP endpoints.
pub(super) const ENDPOINTS: &str = "CROFFLE_MCP_ENDPOINTS";
/// Set, with the mock's URL, only for the child process of
/// [`operator_listed_loopback_endpoints_serve_assigned_bots`].
const CHILD_URL: &str = "CROFFLE_TEST_MCP_URL";
/// Longest run of that child process.
pub(super) const CHILD_WAIT: Duration = Duration::from_secs(120);
/// The mock's session ID.
pub(super) const SESSION: &str = "mock-session-1";
/// Protocol versions the engine accepts.
const VERSIONS: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];

/// Bot, session, and running turn of a tool call.
#[derive(Clone, Copy)]
pub(super) struct Turn {
    pub(super) bot: i64,
    session: i64,
    pub(super) turn: i64,
}

impl Turn {
    pub(super) fn main(setup: &Setup) -> Self {
        Self {
            bot: setup.bot,
            session: setup.session,
            turn: setup.turn,
        }
    }

    /// The chat of a new bot `name` with a running turn.
    pub(super) async fn of(setup: &Setup, name: &str) -> Self {
        let (bot, session, turn) = setup.chat_of(name).await;
        Self { bot, session, turn }
    }
}

fn action(request: &Value) -> String {
    format!("/mcp {request}")
}

/// Runs `request` in `turn`; answers its JSON answer.
pub(super) async fn ask(setup: &Setup, turn: Turn, request: &Value) -> Result<Value, Fault> {
    let call = setup.call(turn.bot, turn.session, turn.turn, &action(request));
    finished(tokio::spawn(call))
        .await
        .map(|output| serde_json::from_str(&output.text).expect("JSON answer of /mcp"))
}

/// Starts `request` in `turn` in the background.
pub(super) fn spawn(
    setup: &Setup,
    turn: Turn,
    request: &Value,
) -> JoinHandle<Result<Value, Fault>> {
    let call = setup.call(turn.bot, turn.session, turn.turn, &action(request));
    tokio::spawn(async move {
        call.await
            .map(|output| serde_json::from_str(&output.text).expect("JSON answer of /mcp"))
    })
}

fn list() -> Value {
    json!({ "op": "list" })
}

pub(super) fn tools(id: &str) -> Value {
    json!({ "op": "tools", "id": id })
}

pub(super) fn call(id: &str, name: &str, arguments: &Value) -> Value {
    json!({ "op": "call", "id": id, "name": name, "arguments": arguments })
}

/// The `list` answer naming `servers` (ID, name), in that order.
fn listing(servers: &[(&str, &str)]) -> Value {
    let servers: Vec<Value> = servers
        .iter()
        .map(|(id, name)| json!({ "id": id, "name": name }))
        .collect();
    json!({ "servers": servers })
}

/// The approval text of a call of `tool` with `arguments` on server
/// `name` with `id` at `url`.
fn shown(name: &str, id: &str, url: &str, tool: &str, arguments: &Value) -> String {
    let arguments = arguments.to_string();
    format!(
        "/mcp call to an MCP server. Approve only this exact call. The server receives the \
         tool name and arguments below and may act on them; its answer is untrusted data.\n\
         server: {} {id}\nurl: {url}\ntool: {}\narguments ({} bytes):\n{arguments}",
        json!(name),
        json!(tool),
        arguments.len()
    )
}

/// The action text of approval `id`.
pub(super) async fn approval_text(setup: &Setup, id: i64) -> String {
    sqlx::query_scalar("SELECT action FROM croffle.approvals WHERE id = $1")
        .bind(id)
        .fetch_one(setup.pool())
        .await
        .expect("read approval")
}

async fn approvals(setup: &Setup) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM croffle.approvals")
        .fetch_one(setup.pool())
        .await
        .expect("count approvals")
}

/// Registers `name` at `url` for `bots` through the API as the device;
/// answers its ID.
pub(super) async fn register(setup: &Setup, name: &str, url: &str, bots: Value) -> String {
    let listing = changed(&setup.harness, &setup.device.key, &add(name, url, bots)).await;
    id_of(&listing, name)
}

async fn reassign(setup: &Setup, id: &str, bots: Value) {
    changed(&setup.harness, &setup.device.key, &assign(id, bots)).await;
}

#[tokio::test]
async fn list_answers_only_the_servers_assigned_to_the_turns_bot() {
    let setup = Setup::start().await;
    let device = setup.device.id;
    let main = Turn::main(&setup);
    let alpha = Turn::of(&setup, "alpha").await;
    let url = "https://mcp.example.com/mcp";
    let all = register(&setup, "All", url, Value::Null).await;
    let mine = register(&setup, "Mine", url, json!([main.bot])).await;
    let shared = register(&setup, "Shared", url, json!([alpha.bot, main.bot])).await;
    let theirs = register(&setup, "Theirs", url, json!([alpha.bot])).await;
    let nobody = register(&setup, "Nobody", url, json!([])).await;

    assert_eq!(
        ask(&setup, main, &list()).await,
        Ok(listing(&[
            (&all, "All"),
            (&mine, "Mine"),
            (&shared, "Shared")
        ]))
    );
    assert_eq!(
        ask(&setup, alpha, &list()).await,
        Ok(listing(&[
            (&all, "All"),
            (&shared, "Shared"),
            (&theirs, "Theirs")
        ]))
    );
    // "All" covers a bot created after the assignment.
    let beta = Turn::of(&setup, "beta").await;
    assert_eq!(
        ask(&setup, beta, &list()).await,
        Ok(listing(&[(&all, "All")]))
    );

    // Assignments and removals apply to the next call.
    reassign(&setup, &nobody, Value::Null).await;
    reassign(&setup, &mine, json!([alpha.bot])).await;
    changed(&setup.harness, &setup.device.key, &remove(&all)).await;
    assert_eq!(
        ask(&setup, main, &list()).await,
        Ok(listing(&[(&shared, "Shared"), (&nobody, "Nobody")]))
    );
    assert_eq!(
        ask(&setup, alpha, &list()).await,
        Ok(listing(&[
            (&mine, "Mine"),
            (&shared, "Shared"),
            (&theirs, "Theirs"),
            (&nobody, "Nobody")
        ]))
    );
    assert_eq!(
        ask(&setup, beta, &list()).await,
        Ok(listing(&[(&nobody, "Nobody")]))
    );

    assert_eq!(
        setup.log().await,
        [
            entry("ai_tool", 0, device, "/mcp list"),
            entry("result", 0, device, "ok"),
            entry("ai_tool", 0, device, "/mcp list"),
            entry("result", 0, device, "ok"),
        ]
    );
    assert_eq!(approvals(&setup).await, 0, "listing needs no approval");
    setup.harness.finish().await;
}

/// Every refusal comes before an approval or a request: the bot has no
/// stored policy and the fallback is manual, so a call that got that far
/// would ask, and the servers' public hosts are never contacted.
#[tokio::test]
async fn only_assigned_servers_and_strict_requests_are_accepted() {
    let setup = Setup::start().await;
    let main = Turn::main(&setup);
    let alpha = Turn::of(&setup, "alpha").await;
    let url = "https://mcp.example.com/mcp";
    let mine = register(&setup, "Mine", url, json!([main.bot])).await;
    let theirs = register(&setup, "Theirs", url, json!([alpha.bot])).await;
    let disabled = register(&setup, "Disabled", url, json!([])).await;
    let gone = register(&setup, "Gone", url, Value::Null).await;
    changed(&setup.harness, &setup.device.key, &remove(&gone)).await;
    let arguments = json!({ "text": "hi" });

    let mut refused = Vec::new();
    for id in [theirs.as_str(), disabled.as_str(), gone.as_str()] {
        refused.push(tools(id));
        refused.push(call(id, "echo", &arguments));
    }
    let unknown = "0".repeat(32);
    let credential = fake_credential();
    refused.extend([
        tools(&unknown),
        call(&unknown, "echo", &arguments),
        tools(&mine.to_uppercase()),
        // Missing, malformed, unknown, and model-chosen fields.
        json!({ "op": "tools" }),
        json!({ "op": "tools", "id": 1 }),
        json!({ "op": "tools", "id": mine, "cursor": 1 }),
        json!({ "op": "tools", "id": mine, "cursor": "page-2" }),
        json!({ "op": "tools", "id": mine, "cursor": "x:page-2" }),
        json!({ "op": "tools", "id": mine, "url": url }),
        json!({ "op": "list", "id": mine }),
        json!({ "op": "list", "bot_id": main.bot }),
        json!({ "op": "list", "session_id": main.session }),
        json!({ "op": "call", "id": mine, "name": "echo" }),
        json!({ "op": "call", "id": mine, "arguments": arguments }),
        json!({ "op": "call", "id": mine, "name": 1, "arguments": arguments }),
        call(&mine, "echo", &json!([])),
        call(&mine, "echo", &json!("hi")),
        call(&mine, "echo", &Value::Null),
        json!({ "op": "call", "id": mine, "name": "echo", "arguments": arguments, "headers": {} }),
        json!({ "op": "call", "id": mine, "name": "echo", "arguments": arguments, "bot_id": alpha.bot }),
        json!({ "op": "call", "id": theirs, "name": "echo", "arguments": arguments, "bot_id": alpha.bot }),
        json!({ "op": "call", "id": mine, "name": "echo", "arguments": arguments, "url": url }),
        json!({ "op": "connect", "id": mine }),
        json!({ "id": mine }),
        // Credential-shaped text, and arguments too long to show for
        // approval.
        call(&mine, "echo", &json!({ "token": credential })),
        call(
            &mine,
            "echo",
            &json!({ "text": "a".repeat(MAX_CHAT_TEXT_BYTES) }),
        ),
    ]);
    for request in &refused {
        assert_eq!(
            ask(&setup, main, request).await,
            Err(Fault::Invalid),
            "{request}"
        );
    }
    assert_eq!(approvals(&setup).await, 0, "nothing was asked");
    let logged: Vec<String> = setup
        .log()
        .await
        .into_iter()
        .map(|(kind, ..)| kind)
        .collect();
    assert!(
        logged
            .iter()
            .all(|kind| kind == "ai_tool" || kind == "error"),
        "{logged:?}"
    );

    // The owner of a server is not refused for it.
    assert_eq!(
        ask(&setup, alpha, &list()).await,
        Ok(listing(&[(&theirs, "Theirs")]))
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn manual_calls_show_the_exact_call_and_a_denial_sends_nothing() {
    let setup = Setup::start().await;
    let (device, other) = (setup.device.id, setup.other.id);
    let main = Turn::main(&setup);
    let url = "https://mcp.example.com/v1/mcp";
    let id = register(&setup, "Tickets \"prod\"", url, json!([main.bot])).await;
    // Only the commands category holds MCP calls.
    setup.store_approvals(main.bot, &["commands"]).await;
    let arguments = json!({ "title": "Printer on fire", "priority": 1, "tags": ["ops"] });
    let task = spawn(&setup, main, &call(&id, "create_ticket", &arguments));
    let approval = setup.pending(main.turn, 0).await;
    let text = shown("Tickets \"prod\"", &id, url, "create_ticket", &arguments);
    assert_eq!(approval_text(&setup, approval).await, text);
    assert_eq!(setup.chat.decide(other, approval, false).await, Ok(None));
    assert_eq!(finished(task).await, Err(Fault::Forbidden));

    let log = setup.log().await;
    assert_eq!(
        log.first(),
        Some(&entry("approval_requested", approval, device, &text))
    );
    assert!(
        log.iter()
            .all(|(kind, ..)| kind != "ai_tool" && kind != "result"),
        "a denied call is not run: {log:?}"
    );
    assert_eq!(
        setup.approval(approval).await,
        ("denied".to_owned(), Some(other))
    );
    assert_eq!(approvals(&setup).await, 1);
    setup.harness.finish().await;
}

/// In a group chat, the turn of a member that is not the chat's lead sees
/// and calls its own servers under its own approvals, never the lead's.
#[tokio::test]
async fn a_group_member_uses_its_own_servers_and_approvals() {
    let setup = Setup::start().await;
    let (device, other) = (setup.device.id, setup.other.id);
    let lead = setup.bot;
    let (member, ..) = setup.chat_of("member").await;
    let group: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, members, title) \
         VALUES ($1, false, ARRAY[$1, $2], 'Team') RETURNING id",
    )
    .bind(lead)
    .bind(member)
    .fetch_one(setup.pool())
    .await
    .expect("add group chat");
    let started = v1::Event {
        kind: "ai_started".to_owned(),
        bot_id: member,
        session_id: group,
        ..v1::Event::default()
    };
    let turn = setup
        .events
        .append(device, started)
        .await
        .expect("start turn")
        .cursor;
    sqlx::query(
        "UPDATE croffle.sessions SET ai_turn = $2, \
         lease = nextval('croffle.session_leases'), \
         lease_expires = now() + interval '1 hour' WHERE id = $1",
    )
    .bind(group)
    .bind(turn)
    .execute(setup.pool())
    .await
    .expect("lease group chat");
    let member_turn = Turn {
        bot: member,
        session: group,
        turn,
    };

    let url = "https://mcp.example.com/mcp";
    let leads = register(&setup, "Lead's", url, json!([lead])).await;
    let own = register(&setup, "Member's", url, json!([member])).await;
    // The lead's calls would run at once; the member's wait.
    setup.store_approvals(lead, &[]).await;
    setup.store_approvals(member, &["commands"]).await;

    assert_eq!(
        ask(&setup, member_turn, &list()).await,
        Ok(listing(&[(&own, "Member's")]))
    );
    // The lead never acts in the member's turn.
    let lead_turn = Turn {
        bot: lead,
        ..member_turn
    };
    assert_eq!(ask(&setup, lead_turn, &list()).await, Err(Fault::Conflict));
    let arguments = json!({ "q": "status" });
    assert_eq!(
        ask(&setup, member_turn, &call(&leads, "search", &arguments)).await,
        Err(Fault::Invalid)
    );
    assert_eq!(approvals(&setup).await, 0);

    let task = spawn(&setup, member_turn, &call(&own, "search", &arguments));
    let approval = setup.pending(turn, 0).await;
    assert_eq!(
        approval_text(&setup, approval).await,
        shown("Member's", &own, url, "search", &arguments)
    );
    assert_eq!(setup.chat.decide(other, approval, false).await, Ok(None));
    assert_eq!(finished(task).await, Err(Fault::Forbidden));
    let session: i64 = sqlx::query_scalar("SELECT session_id FROM croffle.approvals WHERE id = $1")
        .bind(approval)
        .fetch_one(setup.pool())
        .await
        .expect("read approval");
    assert_eq!(session, group);
    setup.harness.finish().await;
}

/// What the mock received of one JSON-RPC message.
#[derive(Clone, Debug)]
struct Seen {
    method: String,
    params: Value,
    session: Option<String>,
    version: Option<String>,
}

/// A remote MCP server over Streamable HTTP with JSON answers: `echo`
/// on the first `tools/list` page and `shout` on the second, and calls
/// answered with the tool name and its arguments.
#[derive(Clone, Default)]
struct Mock(Arc<Mutex<Vec<Seen>>>);

impl Mock {
    fn seen(&self) -> Vec<Seen> {
        self.0.lock().expect("mock lock").clone()
    }
}

fn mock_tool(name: &str) -> Value {
    json!({
        "name": name,
        "inputSchema": { "type": "object", "properties": { "text": { "type": "string" } } },
    })
}

fn echoed(tool: &str, arguments: &Value) -> Value {
    json!({ "isError": false, "content": [{ "type": "text", "text": format!("{tool} {arguments}") }] })
}

async fn answer(State(mock): State<Mock>, headers: HeaderMap, body: Bytes) -> Response {
    let message: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let named = |name: &str| {
        headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned)
    };
    let method = message["method"].as_str().unwrap_or_default().to_owned();
    let params = message["params"].clone();
    mock.0.lock().expect("mock lock").push(Seen {
        method: method.clone(),
        params: params.clone(),
        session: named("mcp-session-id"),
        version: named("mcp-protocol-version"),
    });
    let result = match method.as_str() {
        "initialize" => json!({
            "protocolVersion": params["protocolVersion"],
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "mock", "version": "1.0.0" },
        }),
        "notifications/initialized" => return StatusCode::ACCEPTED.into_response(),
        "tools/list" if params["cursor"] == "page-2" => json!({ "tools": [mock_tool("shout")] }),
        "tools/list" => json!({ "tools": [mock_tool("echo")], "nextCursor": "page-2" }),
        "tools/call" => {
            let tool = params["name"].as_str().unwrap_or_default();
            let mut result = echoed(tool, &params["arguments"]);
            result["_meta"] = json!({ "trace": "dropped" });
            result
        }
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    let reply = json!({ "jsonrpc": "2.0", "id": message["id"], "result": result });
    let mut response =
        axum::http::Response::builder().header(header::CONTENT_TYPE, "application/json");
    if method == "initialize" {
        response = response.header("mcp-session-id", SESSION);
    }
    response
        .body(Body::from(reply.to_string()))
        .expect("mock response")
}

/// Runs in a child process of this test binary whose operator lists the
/// mock at `url`, against a fresh engine database.
async fn listed_endpoint(url: &str) {
    assert_eq!(std::env::var(ENDPOINTS).as_deref(), Ok(url));
    let setup = Setup::start().await;
    let (device, other) = (setup.device.id, setup.other.id);
    let main = Turn::main(&setup);
    let alpha = Turn::of(&setup, "alpha").await;
    let local = register(&setup, "Local", url, json!([main.bot])).await;

    // With automatic commands, tools are listed page by page and calls run
    // at once, answered with untrusted metadata dropped.
    setup.store_approvals(main.bot, &[]).await;
    assert_eq!(
        ask(&setup, main, &tools(&local)).await,
        Ok(json!({ "tools": [mock_tool("echo")], "nextCursor": "0:page-2" }))
    );
    let next = json!({ "op": "tools", "id": local, "cursor": "0:page-2" });
    assert_eq!(
        ask(&setup, main, &next).await,
        Ok(json!({ "tools": [mock_tool("shout")], "nextCursor": null }))
    );
    let hi = json!({ "text": "hi" });
    assert_eq!(
        ask(&setup, main, &call(&local, "echo", &hi)).await,
        Ok(echoed("echo", &hi))
    );
    // Another bot's turn reaches nothing.
    let other_bot = json!({ "text": "other bot" });
    assert_eq!(
        ask(&setup, alpha, &call(&local, "echo", &other_bot)).await,
        Err(Fault::Invalid)
    );
    assert_eq!(
        setup.log().await,
        [
            entry("ai_tool", 0, device, "/mcp tools"),
            entry("result", 0, device, "ok"),
            entry("ai_tool", 0, device, "/mcp tools"),
            entry("result", 0, device, "ok"),
            entry("ai_tool", 0, device, "/mcp call"),
            entry("result", 0, device, "ok"),
        ]
    );
    assert_eq!(approvals(&setup).await, 0);

    // With manual commands, the approved call runs for the deciding device.
    setup.store_approvals(main.bot, &["commands"]).await;
    let approved = json!({ "text": "approved" });
    let task = spawn(&setup, main, &call(&local, "echo", &approved));
    let approval = setup.pending(main.turn, 0).await;
    assert_eq!(
        approval_text(&setup, approval).await,
        shown("Local", &local, url, "echo", &approved)
    );
    assert_eq!(setup.chat.decide(other, approval, true).await, Ok(None));
    assert_eq!(finished(task).await, Ok(echoed("echo", &approved)));
    assert_eq!(
        setup.log().await.last(),
        Some(&entry("result", approval, other, "ok"))
    );

    // An assignment withdrawn while the call waits stops it after the
    // approval, before the server sees the call.
    let revoked = json!({ "text": "revoked" });
    let task = spawn(&setup, main, &call(&local, "echo", &revoked));
    let pending = setup.pending(main.turn, approval).await;
    reassign(&setup, &local, json!([alpha.bot])).await;
    assert_eq!(setup.chat.decide(other, pending, true).await, Ok(None));
    assert_eq!(finished(task).await, Err(Fault::Forbidden));
    assert_eq!(
        setup.log().await.last(),
        Some(&entry("error", pending, other, "forbidden"))
    );

    // A denied call is never sent.
    reassign(&setup, &local, Value::Null).await;
    let denied = json!({ "text": "denied" });
    let task = spawn(&setup, main, &call(&local, "echo", &denied));
    let refused = setup.pending(main.turn, pending).await;
    assert_eq!(setup.chat.decide(other, refused, false).await, Ok(None));
    assert_eq!(finished(task).await, Err(Fault::Forbidden));
    setup.harness.finish().await;
}

/// The engine reaches a private endpoint only when the operator lists its
/// exact URL; a test cannot set that list in its own process, which other
/// tests share, so this test serves the mock and runs itself again as a
/// child process with the list set, then checks what the mock received.
#[tokio::test]
async fn operator_listed_loopback_endpoints_serve_assigned_bots() {
    if let Ok(url) = std::env::var(CHILD_URL) {
        return listed_endpoint(&url).await;
    }
    let mock = Mock::default();
    let app = Router::new()
        .route("/mcp", post(answer).delete(|| async { StatusCode::OK }))
        .with_state(mock.clone());
    let server = TestServer::serve(app, IngressPolicy::default()).await;
    let url = format!("http://{}/mcp", server.addr());

    // Unlisted, the endpoint cannot even be registered.
    let harness = Harness::start().await;
    let (_, key) = crate::mcp::pair(&harness, Kind::Device).await;
    crate::support::request_with_body(
        harness.addr(),
        "POST",
        "/api/mcp",
        &[
            "Content-Type: application/json",
            &format!("Authorization: Bearer {key}"),
        ],
        &add("Local", &url, Value::Null).to_string(),
    )
    .await
    .assert_json(400, r#"{"error":"invalid"}"#);
    harness.finish().await;

    let (_, test) = module_path!().split_once("::").expect("crate prefix");
    let test = format!("{test}::operator_listed_loopback_endpoints_serve_assigned_bots");
    let child = tokio::process::Command::new(std::env::current_exe().expect("test binary"))
        .args([test.as_str(), "--exact", "--nocapture", "--test-threads=1"])
        .env(ENDPOINTS, &url)
        .env(CHILD_URL, &url)
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(CHILD_WAIT, child)
        .await
        .expect("child test ends in time")
        .expect("run child test");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && stdout.contains("test result: ok. 1 passed"),
        "child test failed:\n{stdout}\n{stderr}"
    );

    let seen = mock.seen();
    let requests: Vec<(&str, Value)> = seen
        .iter()
        .filter(|seen| seen.method.starts_with("tools/"))
        .map(|seen| {
            let params = if seen.method == "tools/list" {
                json!({ "cursor": seen.params.get("cursor") })
            } else {
                json!({ "name": seen.params["name"], "arguments": seen.params["arguments"] })
            };
            (seen.method.as_str(), params)
        })
        .collect();
    assert_eq!(
        requests,
        [
            ("tools/list", json!({ "cursor": null })),
            ("tools/list", json!({ "cursor": "page-2" })),
            (
                "tools/call",
                json!({ "name": "echo", "arguments": { "text": "hi" } })
            ),
            (
                "tools/call",
                json!({ "name": "echo", "arguments": { "text": "approved" } })
            ),
        ],
        "{seen:?}"
    );
    for message in &seen {
        if message.method == "initialize" {
            let version = message.params["protocolVersion"].as_str();
            assert!(
                version.is_some_and(|version| VERSIONS.contains(&version)),
                "{message:?}"
            );
            assert_eq!(message.session, None, "{message:?}");
        } else {
            assert_eq!(message.session.as_deref(), Some(SESSION), "{message:?}");
            assert!(
                message
                    .version
                    .as_deref()
                    .is_some_and(|version| VERSIONS.contains(&version)),
                "{message:?}"
            );
        }
    }
    assert!(
        seen.iter()
            .filter(|seen| seen.method == "initialize")
            .count()
            >= requests.len(),
        "{seen:?}"
    );
    server.stop().await;
}
