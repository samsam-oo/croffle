//! `/mcp` of AI turns: `list` answers only the remote MCP servers assigned
//! to the turn's bot (every bot's, its own selection, never another bot's
//! or a disabled one), following assignments and removals at once and
//! covering bots created later; `tools` and `call` name only such servers
//! and strict requests, refused before any approval or network access; a
//! call waits for an approval under the bot's `mcp` mode that shows the
//! exact server, tool, and arguments, and a denied call sends nothing. The
//! events of the others name the server with the tool or page and nothing
//! else, and only for a request it is assigned for. A non-lead member of a
//! group chat uses its own servers and approvals.
//! Real traffic runs against a loopback mock that the operator lists in
//! `CROFFLE_MCP_ENDPOINTS`, set only for a child process of this test
//! binary, since the engine reads that list once per process. Servers that
//! a paired node calls run against mock nodes that speak the node wire:
//! only the named node is asked, one session per request, and an assignment
//! or grant withdrawn on the way stops the request or withholds its answer.
//! So does closing the node to the bot, and a bot that may not use a node
//! never sees its servers. One registered with its command also needs the
//! node's `shell` scope at each step, and an approval that shows the command
//! to list its tools.
//! `tools` with a `query` follows the server's pages itself and answers only
//! the tools that match; a turn reads a server that the engine calls once, but
//! never searches past a withdrawn assignment, and a program still starts for
//! one approved page at a time. The query is stored nowhere.
//! Nested in [`super`] for its [`Setup`].

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use croffle_engine::node_wire::{MAX_TEXT, MCP};
use croffle_proto::MAX_CHAT_TEXT_BYTES;

use super::*;
use crate::fakes::assert_no_secret;
use crate::support::RawResponse;
use crate::support::mcp::{add, add_on, add_stdio, assign, changed, id_of, remove};

/// The operator's allow list of private MCP endpoints.
pub(super) const ENDPOINTS: &str = "CROFFLE_MCP_ENDPOINTS";
/// Set, with the mock's URL, only for the child process of
/// [`operator_listed_loopback_endpoints_serve_assigned_bots`] or
/// [`a_turn_reads_a_searched_server_once`].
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

/// A `tools` request for the tools of server `id` that match `query`.
fn search(id: &str, query: &str) -> Value {
    json!({ "op": "tools", "id": id, "query": query })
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
        // A query says something, in at most 256 bytes, of one target.
        search(&mine, ""),
        search(&mine, " \t\n"),
        search(&mine, "--"),
        search(&mine, &"q".repeat(257)),
        search(&mine, &"é".repeat(129)),
        json!({ "op": "tools", "id": mine, "query": 1 }),
        json!({ "op": "tools", "id": [mine], "query": "echo" }),
        json!({ "op": "tools", "query": "echo" }),
        json!({ "op": "tools", "id": mine, "query": "echo", "cursor": "p2:0:page-2" }),
        json!({ "op": "list", "query": "echo" }),
        search(&theirs, "echo"),
        search(&unknown, "echo"),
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
    // Refused alike where calls run without asking, and the log tells
    // nothing of what was asked for.
    for _ in 0..2 {
        for request in &refused {
            assert_eq!(
                ask(&setup, main, request).await,
                Err(Fault::Invalid),
                "{request}"
            );
        }
        setup.store_approvals(main.bot, &[]).await;
    }
    assert_eq!(approvals(&setup).await, 0, "nothing was asked");
    let logged = setup.log().await;
    let bare = ["/mcp list", "/mcp tools", "/mcp call"];
    assert!(
        logged.iter().all(|(kind, .., text)| match kind.as_str() {
            "ai_tool" => bare.contains(&text.as_str()),
            kind => kind == "error" && text == "invalid",
        }),
        "{logged:?}"
    );

    // Once the turn is stopped no step can be logged, so nothing is sent
    // either: the server would be unreachable, not a conflict.
    sqlx::query("UPDATE croffle.sessions SET cancel_requested = true WHERE id = $1")
        .bind(main.session)
        .execute(setup.pool())
        .await
        .expect("stop the turn");
    for request in [tools(&mine), call(&mine, "echo", &arguments)] {
        assert_eq!(ask(&setup, main, &request).await, Err(Fault::Conflict));
    }
    assert_eq!(setup.log().await, logged);

    // The owner of a server is not refused for it.
    assert_eq!(
        ask(&setup, alpha, &list()).await,
        Ok(listing(&[(&theirs, "Theirs")]))
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn secret_templates_refuse_node_relays_http_and_stdio_before_approval() {
    let setup = Setup::start().await;
    let turn = Turn::main(&setup);
    let (node, linked) = mcp_node(&setup, 11).await;
    grant(&setup, &node, MCP | SHELL).await;
    let https = register_on(
        &setup,
        node.id,
        "HTTPS relay",
        "https://mcp.example.com/mcp",
        json!([turn.bot]),
    )
    .await;
    let http = register_on(
        &setup,
        node.id,
        "HTTP relay",
        "http://127.0.0.1:3845/mcp",
        json!([turn.bot]),
    )
    .await;
    let stdio = register_program(&setup, node.id, turn).await;
    // A public-looking reference must not reach Vault or the relay. No Vault
    // key is configured in this process, and no item values are ever opened.
    let arguments =
        json!({"nested":[{"value":"<vault:0123456789abcdef0123456789abcdef:password>"}]});
    for id in [https, http, stdio] {
        assert_eq!(
            ask(&setup, turn, &call(&id, "echo", &arguments)).await,
            Err(Fault::Forbidden)
        );
    }
    assert_eq!(approvals(&setup).await, 0);
    grant(&setup, &node, 0).await;
    silent(linked).await;
    setup.harness.finish().await;
}

#[tokio::test]
async fn manual_calls_show_the_exact_call_and_a_denial_sends_nothing() {
    let setup = Setup::start().await;
    let (device, other) = (setup.device.id, setup.other.id);
    let main = Turn::main(&setup);
    let url = "https://mcp.example.com/v1/mcp";
    let id = register(&setup, "Tickets \"prod\"", url, json!([main.bot])).await;
    // The `mcp` category alone holds MCP calls.
    setup.store_approvals(main.bot, &["mcp"]).await;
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

/// MCP use and node commands are decided apart: neither category holds or
/// releases the other.
#[tokio::test]
async fn mcp_use_and_commands_follow_their_own_categories() {
    let mut setup = Setup::start().await;
    let other = setup.other.id;
    let main = Turn::main(&setup);
    let (node, mut linked) = mcp_node(&setup, 4).await;
    let url = "stdio://files";
    let id = register_on(&setup, node.id, "Files", url, json!([main.bot])).await;
    let arguments = json!({ "path": "notes" });
    let request = call(&id, "read", &arguments);

    setup.store_approvals(main.bot, &["mcp"]).await;
    let task = setup.spawn(main.turn, RISKY);
    let (command, name, _) = setup.link.task().await;
    assert_eq!(name, "shell");
    setup.link.answer(command, "removed", false).await;
    assert_eq!(finished(task).await, Ok("removed".to_owned()));
    let task = spawn(&setup, main, &request);
    let held = setup.pending(main.turn, 0).await;
    assert_eq!(setup.chat.decide(other, held, false).await, Ok(None));
    assert_eq!(finished(task).await, Err(Fault::Forbidden));

    setup.store_approvals(main.bot, &["commands"]).await;
    let task = spawn(&setup, main, &request);
    let params = json!({ "name": "read", "arguments": arguments });
    let sent = requested(&mut linked, url, "tools/call", params).await;
    let result = json!({ "result": echoed("read", &arguments) });
    reply(&mut linked, sent, "result", result).await;
    assert_eq!(finished(task).await, Ok(echoed("read", &arguments)));
    let task = setup.spawn(main.turn, RISKY);
    let held = setup.pending(main.turn, held).await;
    assert_eq!(setup.chat.decide(other, held, false).await, Ok(None));
    assert_eq!(finished(task).await, Err(Fault::Forbidden));
    assert_eq!(approvals(&setup).await, 2);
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
    setup.store_approvals(member, &["mcp"]).await;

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

/// Links the node with `key`, offering `scopes`, which must all be granted.
async fn link(setup: &Setup, key: &str, scopes: u32) -> Node {
    let (ws, _) = connect_async(format!("ws://{}/node", setup.harness.addr()))
        .await
        .expect("upgrade accepted");
    let mut node = Node(ws);
    node.send(Frame {
        kind: "auth".to_owned(),
        text: key.to_owned(),
        scopes,
        ..Frame::default()
    })
    .await;
    let ready = node.next().await;
    assert_eq!((ready.kind.as_str(), ready.scopes), ("ready", scopes));
    node
}

/// A paired and linked node granted only `mcp`.
async fn mcp_node(setup: &Setup, host: u8) -> (Credentials, Node) {
    let node = pair(setup.pool(), Kind::Node, host).await;
    let linked = regranted(setup, &node, MCP).await;
    (node, linked)
}

/// A new link of `node`, granted and offering exactly `scopes`.
async fn regranted(setup: &Setup, node: &Credentials, scopes: u32) -> Node {
    grant(setup, node, scopes).await;
    link(setup, &node.key, scopes).await
}

/// Replaces the grant of `node`; its link notices within two seconds.
async fn grant(setup: &Setup, node: &Credentials, scopes: u32) {
    nodes::grant(setup.pool(), node.id, scopes)
        .await
        .expect("grant");
}

/// Opens `node`, granted `scopes`, to `bots` alone, or to every bot with
/// null. As the scopes stay the same, so does its link.
async fn open_to(setup: &Setup, node: &Credentials, scopes: u32, bots: Value) {
    let response = crate::support::request_with_body(
        setup.harness.addr(),
        "POST",
        &format!("/api/nodes/{}/scopes", node.id),
        &[
            "Content-Type: application/json",
            "X-Croffle-Scopes: 31",
            &format!("Authorization: Bearer {}", setup.device.key),
        ],
        &json!({ "scopes": scopes, "bot_ids": bots }).to_string(),
    )
    .await;
    assert_eq!(response.status, 200, "{response:?}");
}

/// Reads `node` until the engine ends its link, which must send no frame.
async fn silent(mut node: Node) {
    let ended = async {
        while let Some(Ok(message)) = node.0.next().await {
            assert!(!message.is_binary(), "unexpected frame: {message:?}");
        }
    };
    tokio::time::timeout(WAIT, ended).await.expect("link ends");
}

/// Registers `name` at `url`, called by `node`, for `bots`; answers its ID.
async fn register_on(setup: &Setup, node: i64, name: &str, url: &str, bots: Value) -> String {
    let change = add_on(node, name, url, bots);
    let listing = changed(&setup.harness, &setup.device.key, &change).await;
    id_of(&listing, name)
}

/// A program as a device enters it, with an argument that must stay whole.
fn program() -> Value {
    json!({ "command": "npx", "args": ["-y", "@example/files", "/srv/My \"notes\"; ls"] })
}

/// Registers [`program`] as `Files`, started by `node`, for the bot of
/// `turn`; answers its ID.
async fn register_program(setup: &Setup, node: i64, turn: Turn) -> String {
    let change = add_stdio(node, "Files", program(), json!([turn.bot]));
    let listing = changed(&setup.harness, &setup.device.key, &change).await;
    id_of(&listing, "Files")
}

/// The lines of an approval that name [`program`], registered as `id` and
/// started by `node`.
fn program_lines(id: &str, node: i64) -> String {
    format!(
        "server: \"Files\" {id}\nnode: {node}\ncommand: \"npx\"\n\
         args: [\"-y\",\"@example/files\",\"/srv/My \\\"notes\\\"; ls\"]"
    )
}

/// The approval text of listing the first tools of the program that
/// `target` names.
fn listing_text(target: &str) -> String {
    format!(
        "/mcp tools of an MCP server. Approve only this exact request. The node runs the \
         command below, without a shell and with the rights of its user, to list the server's \
         tools. No tool is called; the answer is untrusted data.\n{target}"
    )
}

/// The next frame of `node`, which must be a task calling `method`; answers
/// its ID and params.
async fn asked(node: &mut Node, method: &str) -> (u64, Value) {
    let task = node.next().await;
    assert_eq!(task.kind, "task", "{task:?}");
    let mut call: Value = serde_json::from_str(&task.text).expect("task is JSON");
    let params = call["params"].take();
    assert_eq!(
        call,
        json!({ "jsonrpc": "2.0", "id": task.id, "method": method, "params": null })
    );
    (task.id, params)
}

/// Answers task `id` with a frame of `kind` carrying `outcome`, an object
/// with `result` or `error`.
async fn reply(node: &mut Node, id: u64, kind: &str, mut outcome: Value) {
    outcome["jsonrpc"] = "2.0".into();
    outcome["id"] = id.into();
    node.send(Frame {
        kind: kind.to_owned(),
        id,
        text: outcome.to_string(),
        ..Frame::default()
    })
    .await;
}

/// Takes the next request to open a session at `url` without answering it.
async fn opening(node: &mut Node, url: &str) -> u64 {
    let (id, params) = asked(node, "croffle/mcp.open").await;
    assert_eq!(params, json!({ "url": url }));
    id
}

/// Like [`opening`], for a session with [`program`].
async fn starting(node: &mut Node) -> u64 {
    let (id, params) = asked(node, "croffle/mcp.open").await;
    assert_eq!(params, json!({ "stdio": program() }));
    id
}

/// Opens the next session at `url` and takes its one request, which must be
/// `method` with `params`; answers that task's ID.
async fn requested(node: &mut Node, url: &str, method: &str, params: Value) -> u64 {
    let session = opening(node, url).await;
    proceeded(node, session, method, params).await
}

/// Answers that `session` is open and takes its one request, which must be
/// `method` with `params`; answers that task's ID.
async fn proceeded(node: &mut Node, session: u64, method: &str, params: Value) -> u64 {
    reply(node, session, "result", json!({ "result": {} })).await;
    let (id, request) = asked(node, "croffle/mcp.request").await;
    assert_eq!(
        request,
        json!({ "session": session, "method": method, "params": params })
    );
    id
}

/// A tool `name` described as `description`.
fn described(name: &str, description: &str) -> Value {
    let mut tool = mock_tool(name);
    tool["description"] = description.into();
    tool
}

/// Answers the next session at `url`, which must ask for the tools after
/// `cursor`, with `tools` and the cursor `next`.
async fn paged(
    node: &mut Node,
    url: &str,
    cursor: Option<&str>,
    tools: &[Value],
    next: Option<&str>,
) {
    let params = cursor.map_or_else(|| json!({}), |cursor| json!({ "cursor": cursor }));
    let id = requested(node, url, "tools/list", params).await;
    let result = json!({ "result": { "tools": tools, "nextCursor": next } });
    reply(node, id, "result", result).await;
}

/// `GET /api/mcp/nodes/<node>` as the holder of `key`, in the background.
fn catalog(setup: &Setup, key: &str, node: impl std::fmt::Display) -> JoinHandle<RawResponse> {
    let addr = setup.harness.addr();
    let target = format!("/api/mcp/nodes/{node}");
    let auth = format!("Authorization: Bearer {key}");
    tokio::spawn(async move { crate::support::request(addr, "GET", &target, &[&auth]).await })
}

#[tokio::test]
async fn a_server_on_a_node_is_called_only_there_in_one_session_per_request() {
    let setup = Setup::start().await;
    let main = Turn::main(&setup);
    let (node, mut linked) = mcp_node(&setup, 4).await;
    let (other, mut idle) = mcp_node(&setup, 5).await;
    let local = "http://127.0.0.1:3845/mcp";
    let figma = register_on(&setup, node.id, "Figma", local, json!([main.bot])).await;
    let files = register_on(&setup, node.id, "Files", "stdio://files", Value::Null).await;
    setup.store_approvals(main.bot, &[]).await;

    // An answer too long for a plain `result` still passes the projection.
    let task = spawn(&setup, main, &tools(&figma));
    let id = requested(&mut linked, local, "tools/list", json!({})).await;
    let mut long = mock_tool("echo");
    long["description"] = "d".repeat(MAX_TEXT).into();
    long["_meta"] = json!({ "trace": "dropped" });
    let result = json!({ "result": { "tools": [long], "nextCursor": "page-2" } });
    reply(&mut linked, id, "mcp_result", result).await;
    let mut listed = mock_tool("echo");
    listed["description"] = "d".repeat(2048).into();
    assert_eq!(
        finished(task).await,
        Ok(json!({ "tools": [listed], "nextCursor": "p2:0:page-2" }))
    );

    let arguments = json!({ "path": "notes" });
    let task = spawn(&setup, main, &call(&files, "read", &arguments));
    let params = json!({ "name": "read", "arguments": arguments });
    let id = requested(&mut linked, "stdio://files", "tools/call", params).await;
    let answered = |text: &str| {
        let content = json!([{ "type": "text", "text": "a" }, { "type": "text", "text": text }]);
        json!({ "isError": false, "content": content })
    };
    let mut result = answered(&fake_credential());
    result["_meta"] = json!({ "trace": "dropped" });
    reply(&mut linked, id, "result", json!({ "result": result })).await;
    assert_eq!(
        finished(task).await,
        Ok(answered("[withheld: credential-shaped text]"))
    );

    // What the node refuses is told apart, and nothing is sent again.
    for (code, fault) in [
        (-32001, Fault::Forbidden),
        (-32003, Fault::Unauthorized),
        (-32000, Fault::Unavailable),
    ] {
        let task = spawn(&setup, main, &tools(&files));
        let id = opening(&mut linked, "stdio://files").await;
        let error = json!({ "error": { "code": code, "message": "x" } });
        reply(&mut linked, id, "result", error).await;
        assert_eq!(finished(task).await, Err(fault), "{code}");
    }

    // A newer link of the node is not given what the older one was asked.
    let task = spawn(&setup, main, &tools(&files));
    opening(&mut linked, "stdio://files").await;
    let mut newer = link(&setup, &node.key, MCP).await;
    assert_eq!(finished(task).await, Err(Fault::Unavailable));

    // Offline, the node is not replaced by the engine or another node: the
    // first thing the others are asked is what comes after.
    newer.0.close(None).await.expect("close link");
    while let Ok(Some(Ok(_))) = tokio::time::timeout(WAIT, newer.0.next()).await {}
    assert_eq!(
        ask(&setup, main, &tools(&files)).await,
        Err(Fault::Unavailable)
    );
    let task = catalog(&setup, &setup.device.key, other.id);
    let (id, _) = asked(&mut idle, "croffle/mcp.list").await;
    reply(
        &mut idle,
        id,
        "result",
        json!({ "result": { "stdio": [] } }),
    )
    .await;
    task.await
        .expect("request")
        .assert_json(200, r#"{"stdio":[]}"#);
    setup.harness.finish().await;
}

/// The query of the searches below.
const QUERY: &str = "list pull requests";

/// The tool that [`QUERY`] asks for.
fn wanted() -> Value {
    described(
        "list_pull_requests",
        "Lists the pull requests of a project.",
    )
}

/// Three pages of tools, of which only the last has [`wanted`].
fn hub() -> [Vec<Value>; 3] {
    let mut raw = wanted();
    raw["_meta"] = json!({ "trace": "dropped" });
    [
        vec![
            described("send_message", "Sends a message to a channel."),
            described("list_files", "Lists the files of a folder."),
        ],
        vec![described("get_weather", "Tells the weather of a city.")],
        vec![mock_tool("echo"), raw],
    ]
}

/// The engine, not the model, follows the pages, and says when it could not
/// read them all.
#[tokio::test]
async fn a_query_finds_a_tool_on_a_later_page() {
    let setup = Setup::start().await;
    let main = Turn::main(&setup);
    let (node, mut linked) = mcp_node(&setup, 4).await;
    let url = "stdio://hub";
    let id = register_on(&setup, node.id, "Hub", url, json!([main.bot])).await;
    let request = search(&id, QUERY);
    let found = json!({ "tools": [wanted()], "nextCursor": null });
    let partial = json!({ "tools": [wanted()], "nextCursor": null, "truncated": true });

    // Nothing of a node's server is kept, so each query reads it anew.
    let [first, second, third] = hub();
    for _ in 0..2 {
        let task = spawn(&setup, main, &request);
        paged(&mut linked, url, None, &first, Some("a:1")).await;
        paged(&mut linked, url, Some("a:1"), &second, Some("b:2")).await;
        paged(&mut linked, url, Some("b:2"), &third, None).await;
        assert_eq!(finished(task).await, Ok(found.clone()));
    }

    // A server that sends the engine in circles is left.
    let task = spawn(&setup, main, &request);
    paged(&mut linked, url, None, &third, Some("a:1")).await;
    paged(&mut linked, url, Some("a:1"), &second, Some("a:1")).await;
    assert_eq!(finished(task).await, Ok(partial.clone()));

    // What was read before a page failed still counts, but not once access
    // is refused.
    let refused = |code: i64| json!({ "error": { "code": code, "message": "x" } });
    for (code, outcome) in [(-32000, Ok(partial)), (-32001, Err(Fault::Forbidden))] {
        let task = spawn(&setup, main, &request);
        paged(&mut linked, url, None, &third, Some("a:1")).await;
        let params = json!({ "cursor": "a:1" });
        let sent = requested(&mut linked, url, "tools/list", params).await;
        reply(&mut linked, sent, "result", refused(code)).await;
        assert_eq!(finished(task).await, outcome, "{code}");
    }
    let task = spawn(&setup, main, &request);
    let sent = requested(&mut linked, url, "tools/list", json!({})).await;
    reply(&mut linked, sent, "result", refused(-32000)).await;
    assert_eq!(finished(task).await, Err(Fault::Unavailable));

    // More matches than an answer holds are said to be cut.
    let many: Vec<Value> = (0..6)
        .map(|index| mock_tool(&format!("list_pull_requests_{index}")))
        .collect();
    let task = spawn(&setup, main, &request);
    paged(&mut linked, url, None, &many, None).await;
    let answer = finished(task).await.expect("matches");
    let tools = answer["tools"].as_array().expect("tools");
    assert_eq!(tools.len(), 5, "{answer}");
    assert!(tools.iter().all(|tool| many.contains(tool)), "{answer}");
    assert_eq!(answer["truncated"], true);
    assert_eq!(answer["nextCursor"], Value::Null);

    assert_eq!(approvals(&setup).await, 0, "a search needs no approval");
    assert_no_secret(setup.pool(), &[], &[QUERY]).await;
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_query_answers_nothing_once_access_is_withdrawn() {
    let setup = Setup::start().await;
    let main = Turn::main(&setup);
    let (node, mut linked) = mcp_node(&setup, 4).await;
    let url = "stdio://hub";
    let id = register_on(&setup, node.id, "Hub", url, json!([main.bot])).await;
    let request = search(&id, QUERY);

    // Unassigned while a later page is read, the matches before it are
    // withheld too.
    let task = spawn(&setup, main, &request);
    paged(&mut linked, url, None, &[wanted()], Some("a:1")).await;
    let params = json!({ "cursor": "a:1" });
    let sent = requested(&mut linked, url, "tools/list", params).await;
    reassign(&setup, &id, json!([])).await;
    let page = json!({ "result": { "tools": [], "nextCursor": "b:2" } });
    reply(&mut linked, sent, "result", page).await;
    assert_eq!(finished(task).await, Err(Fault::Forbidden));
    assert_eq!(ask(&setup, main, &request).await, Err(Fault::Invalid));

    // Assigned again, the search starts over, which also shows that no
    // further page was asked for.
    reassign(&setup, &id, json!([main.bot])).await;
    let task = spawn(&setup, main, &request);
    paged(&mut linked, url, None, &[wanted()], None).await;
    assert_eq!(
        finished(task).await,
        Ok(json!({ "tools": [wanted()], "nextCursor": null }))
    );

    // What the turn has seen is no way around the node's grant.
    grant(&setup, &node, SHELL).await;
    assert_eq!(ask(&setup, main, &request).await, Err(Fault::Forbidden));
    setup.harness.finish().await;
}

/// A manual search never starts a program for more than the one page that
/// was approved, nor shows the query in the approval.
#[tokio::test]
async fn a_program_is_searched_one_approved_page_at_a_time() {
    let setup = Setup::start().await;
    let other = setup.other.id;
    let main = Turn::main(&setup);
    let node = pair(setup.pool(), Kind::Node, 4).await;
    let mut linked = regranted(&setup, &node, MCP | SHELL).await;
    let id = register_program(&setup, node.id, main).await;
    setup.store_approvals(main.bot, &["mcp"]).await;
    let first_text = listing_text(&program_lines(&id, node.id));
    let request = search(&id, QUERY);
    let mut next = request.clone();
    next["cursor"] = "p2:0:more".into();

    assert_eq!(
        ask(&setup, main, &search(&id, " ")).await,
        Err(Fault::Invalid)
    );
    assert_eq!(approvals(&setup).await, 0);

    // Denied, it starts nothing: the node is first asked for what follows.
    let task = spawn(&setup, main, &request);
    let mut last = setup.pending(main.turn, 0).await;
    assert_eq!(setup.chat.decide(other, last, false).await, Ok(None));
    assert_eq!(finished(task).await, Err(Fault::Forbidden));

    let irrelevant = json!({ "tools": [mock_tool("echo")], "nextCursor": "more" });
    let relevant = json!({ "tools": [mock_tool("echo"), wanted()] });
    for (request, text, params, page, answer) in [
        (
            &request,
            first_text.clone(),
            json!({}),
            &irrelevant,
            json!({ "tools": [], "nextCursor": "p2:0:more" }),
        ),
        (
            &next,
            format!("{first_text}\ncursor: \"more\""),
            json!({ "cursor": "more" }),
            &relevant,
            json!({ "tools": [wanted()], "nextCursor": null }),
        ),
    ] {
        let task = spawn(&setup, main, request);
        last = setup.pending(main.turn, last).await;
        assert_eq!(approval_text(&setup, last).await, text);
        assert_eq!(setup.chat.decide(other, last, true).await, Ok(None));
        let session = starting(&mut linked).await;
        let sent = proceeded(&mut linked, session, "tools/list", params).await;
        reply(&mut linked, sent, "result", json!({ "result": page })).await;
        assert_eq!(finished(task).await, Ok(answer));
    }
    assert_eq!(approvals(&setup).await, 3);

    // With automatic MCP use the engine reads on by itself, so there is
    // nothing to continue, even while node commands wait.
    setup.store_approvals(main.bot, &["commands"]).await;
    assert_eq!(ask(&setup, main, &next).await, Err(Fault::Invalid));
    let task = spawn(&setup, main, &request);
    for (params, page) in [
        (json!({}), &irrelevant),
        (json!({ "cursor": "more" }), &relevant),
    ] {
        let session = starting(&mut linked).await;
        let sent = proceeded(&mut linked, session, "tools/list", params).await;
        reply(&mut linked, sent, "result", json!({ "result": page })).await;
    }
    assert_eq!(
        finished(task).await,
        Ok(json!({ "tools": [wanted()], "nextCursor": null }))
    );
    assert_eq!(approvals(&setup).await, 3);
    assert_no_secret(setup.pool(), &[], &[QUERY]).await;
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_node_gets_no_call_and_a_bot_no_answer_once_access_is_withdrawn() {
    let setup = Setup::start().await;
    let other = setup.other.id;
    let main = Turn::main(&setup);
    let (node, mut linked) = mcp_node(&setup, 4).await;
    let url = "stdio://files";
    let id = register_on(&setup, node.id, "Files", url, json!([main.bot])).await;
    let arguments = json!({ "path": "notes" });
    let request = call(&id, "read", &arguments);
    let params = json!({ "name": "read", "arguments": arguments });
    setup.store_approvals(main.bot, &["mcp"]).await;

    // The approval names the node; a denied call is not even opened.
    let task = spawn(&setup, main, &request);
    let denied = setup.pending(main.turn, 0).await;
    let text = shown("Files", &id, url, "read", &arguments);
    let line = format!("\nnode: {}\nurl: ", node.id);
    assert_eq!(
        approval_text(&setup, denied).await,
        text.replacen("\nurl: ", &line, 1)
    );
    assert_eq!(setup.chat.decide(other, denied, false).await, Ok(None));
    assert_eq!(finished(task).await, Err(Fault::Forbidden));

    // Reassigned after the handshake began, the approved call is not sent.
    let task = spawn(&setup, main, &request);
    let approval = setup.pending(main.turn, denied).await;
    assert_eq!(setup.chat.decide(other, approval, true).await, Ok(None));
    let session = opening(&mut linked, url).await;
    reassign(&setup, &id, json!([])).await;
    reply(&mut linked, session, "result", json!({ "result": {} })).await;
    assert_eq!(finished(task).await, Err(Fault::Forbidden));
    assert_eq!(
        setup.log().await.last(),
        Some(&entry("error", approval, other, "forbidden"))
    );

    // Reassigned while the server works, its answer is withheld. That this
    // begins with a new session shows that the call before was never sent.
    reassign(&setup, &id, json!([main.bot])).await;
    setup.store_approvals(main.bot, &[]).await;
    let task = spawn(&setup, main, &request);
    let sent = requested(&mut linked, url, "tools/call", params).await;
    reassign(&setup, &id, json!([])).await;
    let result = json!({ "result": echoed("read", &arguments) });
    reply(&mut linked, sent, "result", result).await;
    assert_eq!(finished(task).await, Err(Fault::Forbidden));

    // Without the grant, or the node, the registration alone is not enough.
    reassign(&setup, &id, json!([main.bot])).await;
    nodes::grant(setup.pool(), node.id, SHELL)
        .await
        .expect("replace the grant");
    assert_eq!(ask(&setup, main, &request).await, Err(Fault::Forbidden));
    Auth::new(setup.pool().clone())
        .revoke(node.id)
        .await
        .expect("revoke");
    assert_eq!(ask(&setup, main, &request).await, Err(Fault::Forbidden));
    setup.harness.finish().await;
}

/// The whole of a cut result answers queries in later turns of the chat too,
/// without an approval or another request to the server, and only for the bot
/// and chat that called while the server is assigned as it was.
#[tokio::test]
async fn a_cut_result_is_queried_by_its_own_bot_and_chat_alone() {
    let setup = Setup::start().await;
    let (device, other) = (setup.device.id, setup.other.id);
    let main = Turn::main(&setup);
    let alpha = Turn::of(&setup, "alpha").await;
    let (node, mut linked) = mcp_node(&setup, 4).await;
    let url = "stdio://files";
    let id = register_on(&setup, node.id, "Files", url, Value::Null).await;
    setup.store_approvals(main.bot, &["mcp"]).await;
    let arguments = json!({ "path": "notes" });
    let params = json!({ "name": "read", "arguments": arguments });

    let task = spawn(&setup, main, &call(&id, "read", &arguments));
    let approval = setup.pending(main.turn, 0).await;
    assert_eq!(setup.chat.decide(other, approval, true).await, Ok(None));
    let sent = requested(&mut linked, url, "tools/call", params).await;
    let marker = "marker-of-row";
    let rows: Vec<Value> = (0..900)
        .map(|n| json!({ "n": n, "name": format!("{marker}-{n}") }))
        .collect();
    let text = json!({ "rows": rows }).to_string();
    let content = json!([{ "type": "text", "text": text }]);
    let result = json!({ "result": { "content": content } });
    reply(&mut linked, sent, "mcp_result", result).await;
    let answer = finished(task).await.expect("a cut answer");
    assert!(answer.to_string().chars().count() <= 8000);
    assert_eq!(answer["value"]["rows"][0], rows[0]);
    assert_eq!(answer["abridged"]["kept"][0]["of"], 900);

    let query = |result: &Value| json!({ "op": "query", "result": result, "query": "rows[-1]" });
    let request = query(&answer["abridged"]["result"]);
    let last = json!({ "value": rows[899] });
    assert_eq!(ask(&setup, main, &request).await, Ok(last.clone()));
    let log = setup.log().await;
    assert_eq!(
        log[log.len() - 2..],
        [
            entry("ai_tool", 0, device, r#"/mcp query {"service":"Files"}"#),
            entry("result", 0, device, "ok"),
        ]
    );
    assert_no_secret(setup.pool(), &[], &[marker, "rows[-1]"]).await;

    // Assigned the same server, another bot still has no such result; nor
    // is there a hint why.
    for (turn, request) in [
        (alpha, request.clone()),
        (main, query(&json!("r1-0000"))),
        (main, query(&json!(1))),
        (
            main,
            json!({ "op": "query", "result": answer["abridged"]["result"] }),
        ),
    ] {
        assert_eq!(
            ask(&setup, turn, &request).await,
            Err(Fault::Invalid),
            "{request}"
        );
    }
    let log = setup.log().await;
    assert_eq!(
        log[log.len() - 2..],
        [
            entry("ai_tool", 0, device, "/mcp query"),
            entry("error", 0, device, "invalid"),
        ]
    );

    // Neither unassigned, nor on a node closed to the bot, is it read.
    reassign(&setup, &id, json!([alpha.bot])).await;
    assert_eq!(ask(&setup, main, &request).await, Err(Fault::Invalid));
    reassign(&setup, &id, Value::Null).await;
    open_to(&setup, &node, MCP, json!([alpha.bot])).await;
    assert_eq!(ask(&setup, main, &request).await, Err(Fault::Invalid));
    open_to(&setup, &node, MCP, Value::Null).await;
    assert_eq!(ask(&setup, main, &request).await, Ok(last));

    assert_eq!(approvals(&setup).await, 1, "a query needs no approval");
    setup.harness.finish().await;
    // The node was asked for nothing after the call.
    silent(linked).await;
}

/// Under manual approvals a refused bot is not even asked about, and the
/// first thing the node hears is the request of a bot that may use it.
#[tokio::test]
async fn a_server_on_a_node_is_only_for_the_bots_of_both() {
    let setup = Setup::start().await;
    let main = Turn::main(&setup);
    let alpha = Turn::of(&setup, "alpha").await;
    let both = MCP | SHELL;
    let node = pair(setup.pool(), Kind::Node, 4).await;
    let mut linked = regranted(&setup, &node, both).await;
    let url = "stdio://files";
    let public = "https://mcp.example.com/mcp";
    let remote = register(&setup, "Remote", public, Value::Null).await;
    let all = register_on(&setup, node.id, "All", url, Value::Null).await;
    let program = register_program(&setup, node.id, main).await;
    let theirs = register_on(&setup, node.id, "Theirs", url, json!([alpha.bot])).await;

    open_to(&setup, &node, both, json!([alpha.bot])).await;
    assert_eq!(
        ask(&setup, main, &list()).await,
        Ok(listing(&[(&remote, "Remote")]))
    );
    for id in [&all, &program, &theirs] {
        for request in [
            tools(id),
            search(id, QUERY),
            call(id, "read", &json!({ "path": "notes" })),
        ] {
            assert_eq!(
                ask(&setup, main, &request).await,
                Err(Fault::Invalid),
                "{request}"
            );
        }
    }
    assert_eq!(approvals(&setup).await, 0);

    // The node being for a bot does not assign it a server.
    assert_eq!(
        ask(&setup, alpha, &list()).await,
        Ok(listing(&[
            (&remote, "Remote"),
            (&all, "All"),
            (&theirs, "Theirs")
        ]))
    );
    let task = spawn(&setup, alpha, &tools(&theirs));
    let sent = requested(&mut linked, url, "tools/list", json!({})).await;
    let result = json!({ "result": { "tools": [mock_tool("read")] } });
    reply(&mut linked, sent, "result", result).await;
    assert_eq!(
        finished(task).await,
        Ok(json!({ "tools": [mock_tool("read")], "nextCursor": null }))
    );

    // For no bot, then for every one, bots created since included.
    open_to(&setup, &node, both, json!([])).await;
    assert_eq!(
        ask(&setup, alpha, &list()).await,
        Ok(listing(&[(&remote, "Remote")]))
    );
    assert_eq!(ask(&setup, alpha, &tools(&all)).await, Err(Fault::Invalid));
    open_to(&setup, &node, both, Value::Null).await;
    let beta = Turn::of(&setup, "beta").await;
    assert_eq!(
        ask(&setup, beta, &list()).await,
        Ok(listing(&[(&remote, "Remote"), (&all, "All")]))
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_node_closed_to_the_bot_on_the_way_gets_no_call_and_gives_no_answer() {
    let setup = Setup::start().await;
    let other = setup.other.id;
    let main = Turn::main(&setup);
    let (node, mut linked) = mcp_node(&setup, 4).await;
    let url = "stdio://files";
    let id = register_on(&setup, node.id, "Files", url, Value::Null).await;
    let arguments = json!({ "path": "notes" });
    let request = call(&id, "read", &arguments);
    let params = json!({ "name": "read", "arguments": arguments });
    setup.store_approvals(main.bot, &["mcp"]).await;

    // Closed while the approval waits, the approved call opens no session.
    let task = spawn(&setup, main, &request);
    let approval = setup.pending(main.turn, 0).await;
    open_to(&setup, &node, MCP, json!([])).await;
    assert_eq!(setup.chat.decide(other, approval, true).await, Ok(None));
    assert_eq!(finished(task).await, Err(Fault::Forbidden));
    assert_eq!(
        setup.log().await.last(),
        Some(&entry("error", approval, other, "forbidden"))
    );

    // Closed after the handshake began, the call is not sent. That this and
    // the next one begin with a new session shows that nothing else was.
    setup.store_approvals(main.bot, &[]).await;
    open_to(&setup, &node, MCP, json!([main.bot])).await;
    let task = spawn(&setup, main, &request);
    let session = opening(&mut linked, url).await;
    open_to(&setup, &node, MCP, json!([])).await;
    reply(&mut linked, session, "result", json!({ "result": {} })).await;
    assert_eq!(finished(task).await, Err(Fault::Forbidden));

    // Closed while the server works, its answer is withheld.
    open_to(&setup, &node, MCP, json!([main.bot])).await;
    let task = spawn(&setup, main, &request);
    let sent = requested(&mut linked, url, "tools/call", params).await;
    open_to(&setup, &node, MCP, json!([])).await;
    let result = json!({ "result": echoed("read", &arguments) });
    reply(&mut linked, sent, "result", result).await;
    assert_eq!(finished(task).await, Err(Fault::Forbidden));

    // Closed while a search reads on, its earlier matches are withheld too,
    // and nothing the turn has seen answers a later one.
    let request = search(&id, QUERY);
    open_to(&setup, &node, MCP, Value::Null).await;
    let task = spawn(&setup, main, &request);
    paged(&mut linked, url, None, &[wanted()], Some("a:1")).await;
    let params = json!({ "cursor": "a:1" });
    let sent = requested(&mut linked, url, "tools/list", params).await;
    open_to(&setup, &node, MCP, json!([])).await;
    let page = json!({ "result": { "tools": [], "nextCursor": "b:2" } });
    reply(&mut linked, sent, "result", page).await;
    assert_eq!(finished(task).await, Err(Fault::Forbidden));
    assert_eq!(ask(&setup, main, &request).await, Err(Fault::Invalid));

    // Open again, the search starts over on the same link.
    open_to(&setup, &node, MCP, Value::Null).await;
    let task = spawn(&setup, main, &request);
    paged(&mut linked, url, None, &[wanted()], None).await;
    assert_eq!(
        finished(task).await,
        Ok(json!({ "tools": [wanted()], "nextCursor": null }))
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_program_starts_only_for_an_approved_list_or_call_that_shows_it() {
    let setup = Setup::start().await;
    let (device, other) = (setup.device.id, setup.other.id);
    let main = Turn::main(&setup);
    let node = pair(setup.pool(), Kind::Node, 4).await;
    let mut linked = regranted(&setup, &node, MCP | SHELL).await;
    let id = register_program(&setup, node.id, main).await;
    let alias = register_on(&setup, node.id, "Alias", "stdio://files", Value::Null).await;
    setup.store_approvals(main.bot, &["mcp"]).await;
    let target = program_lines(&id, node.id);
    let listing_text = listing_text(&target);

    // The agent is told the name alone, and a bad request asks nobody.
    assert_eq!(
        ask(&setup, main, &list()).await,
        Ok(listing(&[(&id, "Files"), (&alias, "Alias")]))
    );
    let malformed = json!({ "op": "tools", "id": id, "cursor": "x" });
    assert_eq!(ask(&setup, main, &malformed).await, Err(Fault::Invalid));
    assert_eq!(approvals(&setup).await, 0);

    // Denied, neither starts the program: the first thing the node is asked
    // is what is approved after them, on every page anew.
    let page = json!({ "op": "tools", "id": id, "cursor": "p2:0:next" });
    let arguments = json!({ "path": "notes" });
    let request = call(&id, "read", &arguments);
    let call_text = format!(
        "/mcp call to an MCP server. Approve only this exact call. The node runs the command \
         below, without a shell and with the rights of its user. The server receives the tool \
         name and arguments below and may act on them; its answer is untrusted data.\n{target}\n\
         tool: \"read\"\narguments (16 bytes):\n{arguments}"
    );
    let mut last = 0;
    for (request, text) in [
        (tools(&id), listing_text.clone()),
        (page, format!("{listing_text}\ncursor: \"next\"")),
        (request.clone(), call_text),
    ] {
        let task = spawn(&setup, main, &request);
        last = setup.pending(main.turn, last).await;
        assert_eq!(approval_text(&setup, last).await, text);
        assert_eq!(setup.chat.decide(other, last, false).await, Ok(None));
        assert_eq!(finished(task).await, Err(Fault::Forbidden));
    }

    let task = spawn(&setup, main, &tools(&id));
    last = setup.pending(main.turn, last).await;
    assert_eq!(setup.chat.decide(other, last, true).await, Ok(None));
    let session = starting(&mut linked).await;
    let sent = proceeded(&mut linked, session, "tools/list", json!({})).await;
    let result = json!({ "result": { "tools": [mock_tool("read")] } });
    reply(&mut linked, sent, "result", result).await;
    assert_eq!(
        finished(task).await,
        Ok(json!({ "tools": [mock_tool("read")], "nextCursor": null }))
    );
    let listed = last;

    let task = spawn(&setup, main, &request);
    last = setup.pending(main.turn, last).await;
    assert_eq!(setup.chat.decide(other, last, true).await, Ok(None));
    let session = starting(&mut linked).await;
    let params = json!({ "name": "read", "arguments": arguments });
    let sent = proceeded(&mut linked, session, "tools/call", params).await;
    let result = json!({ "result": echoed("read", &arguments) });
    reply(&mut linked, sent, "result", result).await;
    assert_eq!(finished(task).await, Ok(echoed("read", &arguments)));

    // What an alias starts is the operator's choice: listing it asks nobody.
    let task = spawn(&setup, main, &tools(&alias));
    let sent = requested(&mut linked, "stdio://files", "tools/list", json!({})).await;
    reply(
        &mut linked,
        sent,
        "result",
        json!({ "result": { "tools": [] } }),
    )
    .await;
    assert_eq!(
        finished(task).await,
        Ok(json!({ "tools": [], "nextCursor": null }))
    );

    // Each approved request is logged once, by its approval, and only an
    // approval shows the command.
    let log = setup.log().await;
    let of = |kinds: &[&str]| -> Vec<_> {
        log.iter()
            .filter(|(kind, ..)| kinds.contains(&kind.as_str()))
            .cloned()
            .collect()
    };
    assert_eq!(
        of(&["ai_tool", "result", "error"]),
        [
            entry("ai_tool", 0, device, "/mcp list"),
            entry("result", 0, device, "ok"),
            entry("error", 0, device, "invalid"),
            entry("result", listed, other, "ok"),
            entry("result", last, other, "ok"),
            entry(
                "ai_tool",
                0,
                device,
                r#"/mcp tools {"service":"Alias","page":1}"#
            ),
            entry("result", 0, device, "ok"),
        ]
    );
    assert_eq!(of(&["approval_requested"]).len(), 5);
    assert!(
        log.iter()
            .all(|(kind, _, _, text)| kind == "approval_requested" || !text.contains("npx")),
        "{log:?}"
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_program_needs_the_shell_scope_until_its_answer_is_released() {
    let setup = Setup::start().await;
    let device = setup.device.id;
    let main = Turn::main(&setup);
    let node = pair(setup.pool(), Kind::Node, 4).await;
    let both = MCP | SHELL;
    let mut linked = regranted(&setup, &node, both).await;
    let id = register_program(&setup, node.id, main).await;
    let alias = register_on(&setup, node.id, "Alias", "stdio://files", Value::Null).await;
    setup.store_approvals(main.bot, &["commands"]).await;

    // With automatic MCP use it is listed at once, logged by name.
    let task = spawn(&setup, main, &tools(&id));
    let session = starting(&mut linked).await;
    let sent = proceeded(&mut linked, session, "tools/list", json!({})).await;
    let empty = json!({ "result": { "tools": [] } });
    reply(&mut linked, sent, "result", empty.clone()).await;
    assert_eq!(
        finished(task).await,
        Ok(json!({ "tools": [], "nextCursor": null }))
    );
    assert_eq!(
        setup.log().await,
        [
            entry(
                "ai_tool",
                0,
                device,
                r#"/mcp tools {"service":"Files","page":1}"#
            ),
            entry("result", 0, device, "ok"),
        ]
    );

    // Withdrawn while the program starts, the request is not sent.
    let mut linked = regranted(&setup, &node, both).await;
    let task = spawn(&setup, main, &tools(&id));
    let session = starting(&mut linked).await;
    grant(&setup, &node, MCP).await;
    reply(&mut linked, session, "result", json!({ "result": {} })).await;
    assert_eq!(finished(task).await, Err(Fault::Forbidden));
    silent(linked).await;

    // Withdrawn while the tool runs, its answer is withheld.
    let mut linked = regranted(&setup, &node, both).await;
    let arguments = json!({ "path": "notes" });
    let task = spawn(&setup, main, &call(&id, "read", &arguments));
    let session = starting(&mut linked).await;
    let params = json!({ "name": "read", "arguments": arguments });
    let sent = proceeded(&mut linked, session, "tools/call", params).await;
    grant(&setup, &node, MCP).await;
    let result = json!({ "result": echoed("read", &arguments) });
    reply(&mut linked, sent, "result", result).await;
    assert_eq!(finished(task).await, Err(Fault::Forbidden));

    // Granted or offered alone, neither scope starts it.
    for (granted, offered) in [(MCP, MCP), (SHELL, SHELL), (both, SHELL), (both, MCP)] {
        grant(&setup, &node, granted).await;
        linked = link(&setup, &node.key, offered).await;
        for request in [tools(&id), call(&id, "read", &arguments)] {
            assert_eq!(
                ask(&setup, main, &request).await,
                Err(Fault::Forbidden),
                "{granted} {offered}"
            );
        }
    }
    // The last link was not asked for it, and still serves an alias.
    let task = spawn(&setup, main, &tools(&alias));
    let sent = requested(&mut linked, "stdio://files", "tools/list", json!({})).await;
    reply(&mut linked, sent, "result", empty).await;
    assert!(finished(task).await.is_ok());
    setup.harness.finish().await;
}

#[tokio::test]
async fn only_devices_read_the_stdio_servers_of_a_granted_node() {
    let setup = Setup::start().await;
    let device = setup.device.key.as_str();
    let (node, mut linked) = mcp_node(&setup, 4).await;
    let offline = pair(setup.pool(), Kind::Node, 5).await;
    nodes::grant(setup.pool(), offline.id, MCP)
        .await
        .expect("grant");

    crate::support::get(setup.harness.addr(), &format!("/api/mcp/nodes/{}", node.id))
        .await
        .assert_json(401, r#"{"error":"unauthorized"}"#);
    let refusals = [
        (node.key.as_str(), node.id.to_string(), 403, "forbidden"),
        (device, setup.node.id.to_string(), 403, "forbidden"),
        (device, setup.device.id.to_string(), 400, "invalid"),
        (device, "999999".to_owned(), 400, "invalid"),
        (device, "0".to_owned(), 400, "invalid"),
        (device, i64::MAX.to_string(), 400, "invalid"),
        (device, offline.id.to_string(), 503, "unavailable"),
    ];
    for (key, id, status, code) in refusals {
        let response = catalog(&setup, key, id).await.expect("request");
        assert!(response.is_rpc(), "{response:?}");
        response.assert_json(status, &format!(r#"{{"error":"{code}"}}"#));
    }

    // Malformed URLs are not structured catalog requests and cannot revive
    // the retired HTTP surface.
    crate::support::raw_request(
        setup.harness.addr(),
        "GET",
        "/api/mcp/nodes/x",
        &[&format!("Authorization: Bearer {device}")],
    )
    .await
    .assert_json(404, r#"{"error":"not_found"}"#);

    // None of these reached the node: this is the first it is asked.
    for (stdio, status, body) in [
        (
            json!(["figma", "files"]),
            200,
            r#"{"stdio":["figma","files"]}"#,
        ),
        (
            json!(["figma", "/usr/bin/env"]),
            503,
            r#"{"error":"unavailable"}"#,
        ),
    ] {
        let task = catalog(&setup, device, node.id);
        let (id, params) = asked(&mut linked, "croffle/mcp.list").await;
        assert_eq!(params, json!({}));
        let result = json!({ "result": { "stdio": stdio } });
        reply(&mut linked, id, "result", result).await;
        task.await.expect("request").assert_json(status, body);
    }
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

/// A remote MCP server over Streamable HTTP with JSON answers: `tools/list`
/// answered by `page` from its params, and calls with the tool name and its
/// arguments, as an error for `fail`.
#[derive(Clone)]
struct Mock {
    seen: Arc<Mutex<Vec<Seen>>>,
    page: fn(&Value) -> Value,
}

impl Mock {
    fn new(page: fn(&Value) -> Value) -> Self {
        Self {
            seen: Arc::default(),
            page,
        }
    }

    async fn serve(&self) -> TestServer {
        let app = Router::new()
            .route("/mcp", post(answer).delete(|| async { StatusCode::OK }))
            .with_state(self.clone());
        TestServer::serve(app, IngressPolicy::default()).await
    }

    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().expect("mock lock").clone()
    }
}

/// `echo` on the first page and `shout` on the second.
fn echo_page(params: &Value) -> Value {
    if params["cursor"] == "page:2" {
        json!({ "tools": [mock_tool("shout")] })
    } else {
        json!({ "tools": [mock_tool("echo")], "nextCursor": "page:2" })
    }
}

/// The pages of [`hub`].
fn hub_page(params: &Value) -> Value {
    let [first, second, third] = hub();
    match params["cursor"].as_str() {
        None => json!({ "tools": first, "nextCursor": "a:1" }),
        Some("a:1") => json!({ "tools": second, "nextCursor": "b:2" }),
        Some(_) => json!({ "tools": third }),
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
    mock.seen.lock().expect("mock lock").push(Seen {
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
        "tools/list" => (mock.page)(&params),
        "tools/call" => {
            let tool = params["name"].as_str().unwrap_or_default();
            let mut result = echoed(tool, &params["arguments"]);
            result["isError"] = (tool == "fail").into();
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

/// Runs the test `name` of this module again as a child process whose
/// operator lists the mock at `url`; it must pass.
async fn in_child(name: &str, url: &str) {
    let (_, module) = module_path!().split_once("::").expect("crate prefix");
    let test = format!("{module}::{name}");
    let child = tokio::process::Command::new(std::env::current_exe().expect("test binary"))
        .args([test.as_str(), "--exact", "--nocapture", "--test-threads=1"])
        .env(ENDPOINTS, url)
        .env(CHILD_URL, url)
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

    // With automatic MCP use, tools are listed page by page and calls run
    // at once, answered with untrusted metadata dropped.
    setup.store_approvals(main.bot, &[]).await;
    assert_eq!(
        ask(&setup, main, &tools(&local)).await,
        Ok(json!({ "tools": [mock_tool("echo")], "nextCursor": "p2:0:page:2" }))
    );
    // Also with a cursor from before pages were numbered.
    for cursor in ["p2:0:page:2", "0:page:2"] {
        let next = json!({ "op": "tools", "id": local, "cursor": cursor });
        assert_eq!(
            ask(&setup, main, &next).await,
            Ok(json!({ "tools": [mock_tool("shout")], "nextCursor": null }))
        );
    }
    let hi = json!({ "text": "hi" });
    assert_eq!(
        ask(&setup, main, &call(&local, "echo", &hi)).await,
        Ok(echoed("echo", &hi))
    );
    // The bot reads why a tool failed; the log only tells that it did.
    let mut failed = echoed("fail", &hi);
    failed["isError"] = true.into();
    let fail = call(&local, "fail", &hi);
    assert_eq!(ask(&setup, main, &fail).await, Ok(failed.clone()));
    // Another bot's turn reaches nothing.
    let other_bot = json!({ "text": "other bot" });
    assert_eq!(
        ask(&setup, alpha, &call(&local, "echo", &other_bot)).await,
        Err(Fault::Invalid)
    );
    assert_eq!(
        setup.log().await,
        [
            entry(
                "ai_tool",
                0,
                device,
                r#"/mcp tools {"service":"Local","page":1}"#
            ),
            entry("result", 0, device, "ok"),
            entry(
                "ai_tool",
                0,
                device,
                r#"/mcp tools {"service":"Local","page":2}"#
            ),
            entry("result", 0, device, "ok"),
            entry(
                "ai_tool",
                0,
                device,
                r#"/mcp tools {"service":"Local","continued":true}"#
            ),
            entry("result", 0, device, "ok"),
            entry(
                "ai_tool",
                0,
                device,
                r#"/mcp call {"service":"Local","tool":"echo"}"#
            ),
            entry("result", 0, device, "ok"),
            entry(
                "ai_tool",
                0,
                device,
                r#"/mcp call {"service":"Local","tool":"fail"}"#
            ),
            entry("result", 0, device, "MCP tool failed"),
        ]
    );
    assert_eq!(approvals(&setup).await, 0);

    // With manual MCP use, the approved call runs for the deciding device.
    setup.store_approvals(main.bot, &["mcp"]).await;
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
    let task = spawn(&setup, main, &fail);
    let approval = setup.pending(main.turn, approval).await;
    assert_eq!(setup.chat.decide(other, approval, true).await, Ok(None));
    assert_eq!(finished(task).await, Ok(failed));
    assert_eq!(
        setup.log().await.last(),
        Some(&entry("result", approval, other, "MCP tool failed"))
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
    let mock = Mock::new(echo_page);
    let server = mock.serve().await;
    let url = format!("http://{}/mcp", server.addr());

    // Unlisted, the endpoint cannot even be registered.
    let harness = Harness::start().await;
    let (_, key) = crate::support::mcp::pair(&harness, Kind::Device).await;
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

    in_child(
        "operator_listed_loopback_endpoints_serve_assigned_bots",
        &url,
    )
    .await;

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
            ("tools/list", json!({ "cursor": "page:2" })),
            ("tools/list", json!({ "cursor": "page:2" })),
            (
                "tools/call",
                json!({ "name": "echo", "arguments": { "text": "hi" } })
            ),
            (
                "tools/call",
                json!({ "name": "fail", "arguments": { "text": "hi" } })
            ),
            (
                "tools/call",
                json!({ "name": "echo", "arguments": { "text": "approved" } })
            ),
            (
                "tools/call",
                json!({ "name": "fail", "arguments": { "text": "hi" } })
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

/// Runs like [`listed_endpoint`], with [`hub`] at `url`.
async fn searched_endpoint(url: &str) {
    let setup = Setup::start().await;
    let device = setup.device.id;
    let main = Turn::main(&setup);
    let alpha = Turn::of(&setup, "alpha").await;
    let id = register(&setup, "Hub", url, Value::Null).await;
    let [first, second, _] = hub();
    let found = json!({ "tools": [wanted()], "nextCursor": null });

    for (query, answer) in [
        (QUERY, found.clone()),
        (QUERY, found.clone()),
        ("weather", json!({ "tools": second, "nextCursor": null })),
        ("zebra", json!({ "tools": [], "nextCursor": null })),
    ] {
        assert_eq!(
            ask(&setup, main, &search(&id, query)).await,
            Ok(answer),
            "{query}"
        );
    }
    // Without a query, a page is still the server's own.
    assert_eq!(
        ask(&setup, main, &tools(&id)).await,
        Ok(json!({ "tools": first, "nextCursor": "p2:0:a:1" }))
    );
    let next = json!({ "op": "tools", "id": id, "cursor": "p2:0:a:1" });
    assert_eq!(
        ask(&setup, main, &next).await,
        Ok(json!({ "tools": second, "nextCursor": "p3:0:b:2" }))
    );
    // Another turn reads the server for itself.
    assert_eq!(
        ask(&setup, alpha, &search(&id, QUERY)).await,
        Ok(found.clone())
    );

    // What the turn has read is no way around a withdrawn assignment.
    reassign(&setup, &id, json!([alpha.bot])).await;
    assert_eq!(
        ask(&setup, main, &search(&id, QUERY)).await,
        Err(Fault::Invalid)
    );

    let searched = r#"/mcp tools {"service":"Hub"}"#;
    let mut log = Vec::new();
    for text in [
        searched,
        searched,
        searched,
        searched,
        r#"/mcp tools {"service":"Hub","page":1}"#,
        r#"/mcp tools {"service":"Hub","page":2}"#,
    ] {
        log.push(entry("ai_tool", 0, device, text));
        log.push(entry("result", 0, device, "ok"));
    }
    log.push(entry("ai_tool", 0, device, "/mcp tools"));
    log.push(entry("error", 0, device, "invalid"));
    assert_eq!(setup.log().await, log);
    assert_eq!(approvals(&setup).await, 0);
    assert_no_secret(setup.pool(), &[], &[QUERY, "weather", "zebra"]).await;
    setup.harness.finish().await;
}

/// A turn's later queries are answered from what its first one read; see
/// [`operator_listed_loopback_endpoints_serve_assigned_bots`] for the child
/// process.
#[tokio::test]
async fn a_turn_reads_a_searched_server_once() {
    if let Ok(url) = std::env::var(CHILD_URL) {
        return searched_endpoint(&url).await;
    }
    let mock = Mock::new(hub_page);
    let server = mock.serve().await;
    let url = format!("http://{}/mcp", server.addr());
    in_child("a_turn_reads_a_searched_server_once", &url).await;

    // The first query, the two pages asked for without one, and the other
    // turn; the server is never told a query.
    let seen = mock.seen();
    let listed: Vec<&Value> = seen
        .iter()
        .filter(|seen| seen.method == "tools/list")
        .map(|seen| &seen.params)
        .collect();
    let (first, second, third) = (
        json!({}),
        json!({ "cursor": "a:1" }),
        json!({ "cursor": "b:2" }),
    );
    assert_eq!(
        listed,
        [
            &first, &second, &third, &first, &second, &first, &second, &third
        ],
        "{seen:?}"
    );
    server.stop().await;
}
