use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::extract::State as Shared;
use axum::http::{HeaderMap, Method, Uri};
use axum::response::{IntoResponse, Response};
use reqwest::header::{CONTENT_TYPE, LOCATION};
use tokio::net::TcpListener;

use super::*;
use crate::ingress::IngressPolicy;
use crate::integrations::Account;

const USER: &str = "croffle-user-1";
const TOOL: &str = "GMAIL_SEND_EMAIL";
const ACCOUNTS: &str = "GET /connected_accounts";
const SESSIONS: &str = "POST /tool_router/session";
const TOOLS: &str = "GET /tool_router/session/trs_1/tools";
const EXECUTE: &str = "POST /tool_router/session/trs_1/execute";
const LINK: &str = "POST /tool_router/session/trs_1/link";
const CLOSE: &str = "DELETE /tool_router/session/trs_1";
const REVOKE: &str = "POST /connected_accounts/ca_work/revoke";
const DELETE: &str = "DELETE /connected_accounts/ca_work";

struct Seen {
    call: String,
    query: String,
    body: Value,
}

/// A loopback Composio that answers each `METHOD /path` from its queue,
/// repeating the last answer, and 500 for anything unplanned.
struct Mock {
    key: String,
    answers: Mutex<BTreeMap<String, VecDeque<(u16, Value)>>>,
    seen: Mutex<Vec<Seen>>,
}

impl Mock {
    fn on(&self, call: &str, status: u16, body: Value) -> &Self {
        let mut answers = self.answers.lock().expect("answers");
        answers
            .entry(call.to_owned())
            .or_default()
            .push_back((status, body));
        self
    }

    fn calls(&self) -> Vec<String> {
        let seen = self.seen.lock().expect("seen");
        seen.iter().map(|seen| seen.call.clone()).collect()
    }

    fn body(&self, call: &str) -> Value {
        let seen = self.seen.lock().expect("seen");
        let found = seen.iter().find(|seen| seen.call == call);
        found.expect("call was made").body.clone()
    }

    fn query(&self, call: &str) -> BTreeMap<String, String> {
        let seen = self.seen.lock().expect("seen");
        let found = seen.iter().find(|seen| seen.call == call);
        url::form_urlencoded::parse(found.expect("call was made").query.as_bytes())
            .into_owned()
            .collect()
    }

    /// The query of every call to `call`, in order.
    fn queries(&self, call: &str) -> Vec<Vec<(String, String)>> {
        let seen = self.seen.lock().expect("seen");
        seen.iter()
            .filter(|seen| seen.call == call)
            .map(|seen| {
                url::form_urlencoded::parse(seen.query.as_bytes())
                    .into_owned()
                    .collect()
            })
            .collect()
    }

    /// Waits for the background deletion of the execution session.
    async fn closed(&self) {
        tokio::time::timeout(Duration::from_secs(5), async {
            while !self.calls().iter().any(|call| call == CLOSE) {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("session deleted");
    }
}

async fn answer(
    Shared(mock): Shared<Arc<Mock>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let path = uri.path().strip_prefix("/api/v3.1").unwrap_or("?");
    let call = format!("{method} {path}");
    mock.seen.lock().expect("seen").push(Seen {
        call: call.clone(),
        query: uri.query().unwrap_or_default().to_owned(),
        body: serde_json::from_slice(&body).unwrap_or_default(),
    });
    if headers.get("x-api-key").map(HeaderValue::as_bytes) != Some(mock.key.as_bytes()) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let mut answers = mock.answers.lock().expect("answers");
    let planned = answers.get_mut(&call).and_then(|queue| {
        if queue.len() > 1 {
            queue.pop_front()
        } else {
            queue.front().cloned()
        }
    });
    let (status, body) = planned.unwrap_or((500, Value::Null));
    let status = StatusCode::from_u16(status).expect("status");
    if status.is_redirection() {
        return (status, [(LOCATION, "/api/v3.1/elsewhere")]).into_response();
    }
    let headers = [(CONTENT_TYPE, "application/json")];
    (status, headers, body.to_string()).into_response()
}

fn profile() -> Profile {
    Profile {
        id: "11".repeat(16),
        name: "Home".to_owned(),
        provider: COMPOSIO.to_owned(),
        generation: "22".repeat(32),
        user_id: USER.to_owned(),
    }
}

fn target() -> Target {
    Target {
        profile: profile(),
        account: Account {
            id: format!("app_{}", "33".repeat(16)),
            profile_id: profile().id,
            app: "gmail".to_owned(),
            label: "Work".to_owned(),
            identity: Some("dana@work.example".to_owned()),
            status: CONNECTED.to_owned(),
            bot_ids: None,
            confirm_bot_ids: Vec::new(),
            generation: "44".repeat(32),
            connection_id: "ca_work".to_owned(),
            import_user_id: None,
        },
    }
}

/// [`target`] with its connection imported as `user`'s.
fn imported(user: &str) -> Target {
    let mut target = target();
    target.account.import_user_id = Some(user.to_owned());
    target
}

/// Owner of connections made outside croffle.
const OWNER: &str = "auth0|dana+work@example.com";

/// An active connection `id` of `kind`, whose owner is told if given.
fn held(id: &str, kind: &str, owner: Option<&str>) -> Value {
    let mut held = remote("ACTIVE");
    held["id"] = json!(id);
    held["experimental"] = json!({ "account_type": kind });
    if let Some(owner) = owner {
        held["user_id"] = json!(owner);
    }
    held
}

fn pairs(query: &[(&str, &str)]) -> Vec<(String, String)> {
    query
        .iter()
        .map(|&(name, value)| (name.to_owned(), value.to_owned()))
        .collect()
}

/// A mock of its own, and a client with a key only this test uses.
async fn start(test: &str) -> (Arc<Mock>, Client) {
    let key = format!("fake-project-key-{test}");
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind mock");
    let address = listener.local_addr().expect("mock address");
    let mock = Arc::new(Mock {
        key: key.clone(),
        answers: Mutex::default(),
        seen: Mutex::default(),
    });
    let app = Router::new().fallback(answer).with_state(Arc::clone(&mock));
    tokio::spawn(crate::server::serve(
        listener,
        app,
        IngressPolicy::default(),
        std::future::pending(),
    ));
    test_endpoint(&key, &format!("http://{address}"));
    let client = Client::new(&profile(), Zeroizing::new(key)).expect("client");
    (mock, client)
}

fn remote(status: &str) -> Value {
    json!({
        "id": "ca_work",
        "toolkit": { "slug": "gmail" },
        "auth_config": { "id": "ac_1", "is_disabled": false },
        "is_disabled": false,
        "status": status,
        "state": { "authScheme": "OAUTH2", "val": {
            "status": status,
            "access_token": "REDACTED",
            "displayName": "dana@work.example",
        } },
    })
}

fn items(items: Value) -> Value {
    json!({ "items": items, "next_cursor": null, "total_pages": 1 })
}

/// The answer to a session for the account, limited to `tool` if given.
fn opened(tool: Option<&str>) -> Value {
    let mut answer = json!({
        "session_id": "trs_1",
        "mcp": { "type": "http", "url": "https://backend.composio.dev/mcp" },
        "tool_router_tools": [],
        "config": {
            "user_id": USER,
            "toolkits": { "enabled": ["gmail"] },
            "connected_accounts": { "gmail": ["ca_work"] },
            "instant": false,
            "manage_connections": { "enabled": false },
            "workbench": { "enable": false },
            "multi_account": { "enable": false },
            "proxy_execute": { "enable": false },
            "search": { "enable": false },
            "execute": { "enable_multi_execute": false },
            "preload": { "tools": "all" },
        },
    });
    if let Some(tool) = tool {
        answer["config"]["tools"] = json!({ "gmail": { "enabled": [tool] } });
    }
    answer
}

fn tool(slug: &str, toolkit: &str) -> Value {
    json!({
        "slug": slug,
        "name": slug,
        "description": "Sends an email.",
        "toolkit": { "slug": toolkit, "name": toolkit },
        "input_parameters": { "type": "object", "properties": { "to": { "type": "string" } } },
        "output_parameters": {},
    })
}

/// Plans everything up to a prepared call of [`TOOL`].
fn ready(mock: &Mock) {
    mock.on(ACCOUNTS, 200, items(json!([remote("ACTIVE")])))
        .on(SESSIONS, 201, opened(Some(TOOL)))
        .on(TOOLS, 200, items(json!([tool(TOOL, "gmail")])))
        .on(
            CLOSE,
            200,
            json!({ "session_id": "trs_1", "deleted": true }),
        );
}

#[tokio::test]
async fn a_call_runs_in_a_closed_session_of_one_account_and_one_tool() {
    let (mock, client) = start("call").await;
    ready(&mock);
    let echoed = json!({ "id": "m1", "echo": "fake-project-key-call" });
    mock.on(
        EXECUTE,
        200,
        json!({ "result_type": "completed", "data": { "id": "m1" }, "error": null }),
    )
    .on(
        EXECUTE,
        200,
        json!({ "result_type": "completed", "data": echoed, "error": null }),
    );
    let arguments = json!({ "to": "minji@example.com" });
    let prepared = client.prepare(&target(), TOOL).await.expect("prepared");
    assert!(!mock.calls().iter().any(|call| call == EXECUTE));
    let result = client
        .execute(prepared, arguments.clone())
        .await
        .expect("executed");
    assert_eq!(
        result,
        json!({ "isError": false, "content": [{ "type": "text", "text": "{\"id\":\"m1\"}" }] })
    );
    mock.closed().await;

    let filter = mock.query(ACCOUNTS);
    assert_eq!(filter["connected_account_ids"], "ca_work");
    assert_eq!(filter["user_ids"], USER);
    assert_eq!(
        mock.body(SESSIONS),
        json!({
            "user_id": USER,
            "toolkits": { "enable": ["gmail"] },
            "tools": { "gmail": { "enable": [TOOL] } },
            "connected_accounts": { "gmail": ["ca_work"] },
            "multi_account": { "enable": false },
            "preload": { "tools": "all" },
            "instant": false,
            "manage_connections": { "enable": false },
            "workbench": {
                "enable": false,
                "enable_tool_execution": false,
                "enable_proxy_execution": false,
            },
            "proxy_execute": { "enable": false },
            "search": { "enable": false },
            "execute": { "enable_multi_execute": false },
        })
    );
    assert_eq!(
        mock.body(EXECUTE),
        json!({
            "tool_slug": TOOL,
            "arguments": arguments,
            "enable_auto_workbench_offload": false,
        })
    );

    let prepared = client.prepare(&target(), TOOL).await.expect("prepared");
    let result = client.execute(prepared, json!({})).await.expect("executed");
    assert_eq!(result["content"][0]["text"], guard::WITHHELD);
}

#[tokio::test]
async fn a_session_wider_than_asked_is_refused_and_deleted() {
    let wider = [
        ("/user_id", json!("someone-else")),
        ("/toolkits", json!({ "disabled": [] })),
        ("/connected_accounts", json!({ "gmail": ["ca_personal"] })),
        (
            "/connected_accounts",
            json!({ "gmail": ["ca_work", "ca_personal"] }),
        ),
        ("/tools", Value::Null),
        ("/instant", json!({ "return_instant_charge": false })),
        ("/manage_connections", json!({})),
        ("/workbench/enable", json!(true)),
        ("/multi_account", Value::Null),
        ("/multi_account/enable", json!(true)),
        ("/proxy_execute/enable", json!(true)),
        ("/search/enable", json!(true)),
        ("/execute/enable_multi_execute", json!(true)),
    ];
    for (index, (field, value)) in wider.into_iter().enumerate() {
        let (mock, client) = start(&format!("wider-{index}")).await;
        let mut answer = opened(Some(TOOL));
        *answer["config"].pointer_mut(field).expect("field") = value.clone();
        mock.on(ACCOUNTS, 200, items(json!([remote("ACTIVE")])))
            .on(SESSIONS, 201, answer);
        let fault = client.prepare(&target(), TOOL).await.err();
        assert_eq!(fault, Some(Fault::Forbidden), "{field} {value}");
        mock.closed().await;
        assert!(!mock.calls().iter().any(|call| call == TOOLS), "{field}");
    }
}

#[tokio::test]
async fn only_the_apps_own_tools_can_be_listed_or_prepared() {
    let (mock, client) = start("meta").await;
    for name in ["COMPOSIO_MULTI_EXECUTE_TOOL", "composio_search_tools"] {
        let fault = client.prepare(&target(), name).await.err();
        assert_eq!(fault, Some(Fault::Invalid), "{name}");
    }
    let fault = client.prepare(&target(), "../execute_meta").await.err();
    assert_eq!(fault, Some(Fault::Invalid));
    assert!(mock.calls().is_empty());

    for (index, (listed, fault)) in [
        (json!([]), Fault::Invalid),
        (
            json!([tool("GMAIL_FETCH_EMAILS", "gmail")]),
            Fault::Forbidden,
        ),
        (json!([tool(TOOL, "slack")]), Fault::Forbidden),
        (
            json!([tool(TOOL, "gmail"), tool("COMPOSIO_SEARCH_TOOLS", "gmail")]),
            Fault::Forbidden,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let (mock, client) = start(&format!("listed-{index}")).await;
        mock.on(ACCOUNTS, 200, items(json!([remote("ACTIVE")])))
            .on(SESSIONS, 201, opened(Some(TOOL)))
            .on(TOOLS, 200, items(listed));
        let refused = client.prepare(&target(), TOOL).await.err();
        assert_eq!(refused, Some(fault), "{index}");
        mock.closed().await;
    }

    let (mock, client) = start("unknown-tool").await;
    mock.on(ACCOUNTS, 200, items(json!([remote("ACTIVE")]))).on(
        SESSIONS,
        400,
        json!({ "error": { "message": "bad slug" } }),
    );
    let fault = client.prepare(&target(), "GMAIL_NOPE").await.err();
    assert_eq!(fault, Some(Fault::Invalid));
}

#[tokio::test]
async fn tools_are_paged_as_an_mcp_list() {
    let (mock, client) = start("tools").await;
    mock.on(ACCOUNTS, 200, items(json!([remote("ACTIVE")])))
        .on(SESSIONS, 201, opened(None))
        .on(
            TOOLS,
            200,
            json!({ "items": [tool(TOOL, "gmail")], "next_cursor": "cGFnZTI=" }),
        )
        .on(TOOLS, 200, items(json!([])));
    let page = client.tools(&target(), None).await.expect("first page");
    assert_eq!(
        page,
        json!({
            "tools": [{
                "name": TOOL,
                "description": "Sends an email.",
                "inputSchema": {
                    "type": "object",
                    "properties": { "to": { "type": "string" } },
                },
            }],
            "nextCursor": "cGFnZTI=",
        })
    );
    assert!(!mock.query(TOOLS).contains_key("cursor"));
    mock.closed().await;

    mock.seen.lock().expect("seen").clear();
    let page = client.tools(&target(), Some("cGFnZTI=")).await;
    assert_eq!(page, Ok(json!({ "tools": [] })));
    assert_eq!(mock.query(TOOLS)["cursor"], "cGFnZTI=");
}

#[tokio::test]
async fn an_unusable_connection_never_gets_a_session() {
    let mut disabled = remote("ACTIVE");
    disabled["is_disabled"] = json!(true);
    let mut config_disabled = remote("ACTIVE");
    config_disabled["auth_config"]["is_disabled"] = json!(true);
    for (index, listed) in [
        json!([remote("EXPIRED")]),
        json!([remote("REVOKED")]),
        json!([disabled]),
        json!([config_disabled]),
        json!([]),
    ]
    .into_iter()
    .enumerate()
    {
        let (mock, client) = start(&format!("unusable-{index}")).await;
        mock.on(ACCOUNTS, 200, items(listed));
        let fault = client.prepare(&target(), TOOL).await.err();
        assert_eq!(fault, Some(Fault::Conflict), "{index}");
        assert_eq!(mock.calls(), [ACCOUNTS]);
    }

    let (mock, client) = start("other-generation").await;
    let mut other = target();
    other.profile.generation = "55".repeat(32);
    let fault = client.prepare(&other, TOOL).await.err();
    assert_eq!(fault, Some(Fault::Forbidden));
    assert!(mock.calls().is_empty());
}

#[tokio::test]
async fn results_that_are_not_completed_are_errors_and_never_answered() {
    let (mock, client) = start("outcomes").await;
    ready(&mock);
    mock.on(
        EXECUTE,
        200,
        json!({ "result_type": "failed", "data": {}, "error": "No such label" }),
    )
    .on(
        EXECUTE,
        200,
        json!({
            "result_type": "input_required",
            "input_requests": { "a": { "type": "elicitation", "mode": "form" } },
            "request_state": "state",
        }),
    )
    .on(
        EXECUTE,
        200,
        json!({
            "result_type": "blocked",
            "reason": { "type": "request_blocked", "hook_id": "h" },
            "message": "blocked",
        }),
    )
    .on(EXECUTE, 200, json!({ "result_type": "new_kind" }))
    .on(EXECUTE, 400, Value::Null)
    .on(EXECUTE, 307, Value::Null)
    .on(EXECUTE, 503, Value::Null);
    for text in ["No such label", "did not run", "did not run"] {
        let prepared = client.prepare(&target(), TOOL).await.expect("prepared");
        let result = client.execute(prepared, json!({})).await.expect("result");
        assert_eq!(result["isError"], true);
        let shown = result["content"][0]["text"].as_str().expect("text");
        assert!(shown.contains(text), "{shown}");
    }
    for fault in [
        Fault::Unavailable,
        Fault::Invalid,
        Fault::Unavailable,
        Fault::Unavailable,
    ] {
        let prepared = client.prepare(&target(), TOOL).await.expect("prepared");
        assert_eq!(client.execute(prepared, json!({})).await, Err(fault));
    }
    let calls = mock.calls();
    let sent = calls.iter().filter(|call| *call == EXECUTE).count();
    assert_eq!(sent, 7, "nothing is resent");
    assert!(!calls.iter().any(|call| call.ends_with("/elsewhere")));
}

#[tokio::test]
async fn inspecting_proves_the_connection_and_its_identity() {
    let (mock, client) = start("inspect").await;
    let mut other_app = remote("ACTIVE");
    other_app["toolkit"]["slug"] = json!("slack");
    let mut other_user = remote("ACTIVE");
    other_user["user_id"] = json!("someone-else");
    let mut other_id = remote("ACTIVE");
    other_id["id"] = json!("ca_personal");
    let refused = [
        json!([]),
        json!([other_app]),
        json!([other_user]),
        json!([other_id]),
        json!([remote("ACTIVE"), remote("ACTIVE")]),
    ];
    let count = refused.len();
    for listed in refused {
        mock.on(ACCOUNTS, 200, items(listed));
    }
    for (status, _) in STATUSES {
        mock.on(ACCOUNTS, 200, items(json!([remote(status)])));
    }
    for index in 0..count {
        let fault = client.inspect("gmail", "ca_work").await.err();
        assert_eq!(fault, Some(Fault::Invalid), "{index}");
    }
    for (status, expected) in STATUSES {
        let found = client.inspect("gmail", "ca_work").await.expect("found");
        assert_eq!(found.status, expected, "{status}");
        let connected = expected == CONNECTED;
        assert_eq!(found.verified, connected, "{status}");
        assert_eq!(found.identity.is_some(), connected, "{status}");
    }
}

#[tokio::test]
async fn existing_connections_are_offered_without_their_owners_or_the_key() {
    let (mock, client) = start("existing").await;
    let key = "fake-project-key-existing";
    let mut told = held("ca_told", "PRIVATE", Some(OWNER));
    told["alias"] = json!(format!("x-api-key {key}"));
    told["word_id"] = json!("gmail_red-castle");
    told["data"] = json!({ "access_token": "REDACTED" });
    let mut theirs = held("ca_theirs", "PRIVATE", None);
    theirs["alias"] = json!(" Work mail ");
    theirs["word_id"] = json!("gmail_blue-fox");
    theirs["state"]["val"]["displayName"] = json!(key);
    let mut mine = held("ca_mine", "PRIVATE", None);
    mine.as_object_mut().expect("item").remove("experimental");
    let mut unmanaged = held("ca_shared", "SHARED", None);
    unmanaged["toolkit"]["slug"] = json!("own_app");
    unmanaged["state"] = Value::Null;

    let mut expired = held("ca_expired", "PRIVATE", Some(OWNER));
    expired["status"] = json!("EXPIRED");
    let mut disabled = held("ca_disabled", "PRIVATE", Some(OWNER));
    disabled["is_disabled"] = json!(true);
    let mut config_disabled = held("ca_config", "PRIVATE", Some(OWNER));
    config_disabled["auth_config"]["is_disabled"] = json!(true);
    let mut meta_app = held("ca_meta", "PRIVATE", Some(OWNER));
    meta_app["toolkit"]["slug"] = json!("composio_search");
    let listed = json!([
        told,
        expired,
        theirs,
        disabled,
        mine,
        config_disabled,
        unmanaged,
        meta_app,
        held("ca/../x", "PRIVATE", Some(OWNER)),
        held("ca_kind", "PUBLIC", Some(OWNER)),
        held("ca_owners", "PRIVATE", Some("dana,minji")),
        held("ca_key_owner", "PRIVATE", Some(key)),
    ]);
    mock.on(
        ACCOUNTS,
        200,
        json!({ "items": listed, "next_cursor": "Mg==" }),
    )
    .on(ACCOUNTS, 200, items(json!([{ "id": "ca_mine" }])));

    let page = client.existing(None).await.expect("page");
    let dana = "dana@work.example";
    let offered = |id: &str, app: &str, identity: Value, alias: Value, needs_user_id: bool| {
        json!({
            "id": id,
            "app": app,
            "identity": identity,
            "alias": alias,
            "needs_user_id": needs_user_id,
        })
    };
    assert_eq!(
        serde_json::to_value(page).expect("page serializes"),
        json!({
            "accounts": [
                offered("ca_told", "gmail", json!(dana), json!("gmail_red-castle"), false),
                offered("ca_theirs", "gmail", Value::Null, json!("Work mail"), true),
                offered("ca_mine", "gmail", json!(dana), Value::Null, false),
                offered("ca_shared", "own_app", Value::Null, Value::Null, false),
            ],
            "next_cursor": "Mg==",
        })
    );
    // Only connections whose owner is not told are looked up as our own.
    assert_eq!(
        mock.queries(ACCOUNTS),
        [
            pairs(&[
                ("account_type", "ALL"),
                ("statuses", "ACTIVE"),
                ("limit", "50"),
            ]),
            pairs(&[
                ("connected_account_ids", "ca_theirs,ca_mine"),
                ("user_ids", USER),
                ("limit", "50"),
            ]),
        ]
    );
}

#[tokio::test]
async fn existing_connections_are_paged() {
    let (mock, client) = start("existing-pages").await;
    for cursor in ["", "two words"] {
        let fault = client.existing(Some(cursor)).await.err();
        assert_eq!(fault, Some(Fault::Invalid), "{cursor:?}");
    }
    assert!(mock.calls().is_empty());

    mock.on(ACCOUNTS, 200, json!({ "items": [], "next_cursor": "Mw==" }))
        .on(ACCOUNTS, 400, Value::Null)
        .on(ACCOUNTS, 200, json!({ "items": [], "next_cursor": "a b" }))
        .on(ACCOUNTS, 403, Value::Null);
    let page = client.existing(Some("Mg==")).await.expect("empty page");
    assert!(page.accounts.is_empty());
    assert_eq!(page.next_cursor.as_deref(), Some("Mw=="));
    assert_eq!(mock.query(ACCOUNTS)["cursor"], "Mg==");
    for expected in [Fault::Invalid, Fault::Unavailable, Fault::Unauthorized] {
        let fault = client.existing(Some("Mg==")).await.err();
        assert_eq!(fault, Some(expected));
    }
    assert_eq!(mock.calls(), [ACCOUNTS; 4]);
}

#[tokio::test]
async fn a_private_connection_is_imported_only_as_its_proven_owner() {
    let dana = Some("dana@work.example");
    let lookups = |owner: &str| {
        let any = [
            ("connected_account_ids", "ca_work"),
            ("account_type", "ALL"),
        ];
        let owned = [any[0], any[1], ("user_ids", owner)];
        [pairs(&any), pairs(&owned)]
    };
    // The owner is told by Composio, entered by the user, or our own.
    for (index, (told, entered, owner)) in [
        (Some(OWNER), None, OWNER),
        (Some(OWNER), Some(OWNER), OWNER),
        (None, Some(" auth0|dana+work@example.com\n"), OWNER),
        (None, None, USER),
    ]
    .into_iter()
    .enumerate()
    {
        let (mock, client) = start(&format!("import-{index}")).await;
        mock.on(
            ACCOUNTS,
            200,
            items(json!([held("ca_work", "PRIVATE", told)])),
        );
        let (connection, user) = client
            .import("gmail", "ca_work", dana, entered)
            .await
            .expect("imported");
        assert_eq!(user, owner, "{index}");
        assert_eq!(connection.status, CONNECTED);
        assert_eq!(connection.identity.as_deref(), dana);
        assert!(connection.verified);
        assert_eq!(mock.queries(ACCOUNTS), lookups(owner), "{index}");
        assert_eq!(mock.calls(), [ACCOUNTS; 2], "{index}");
    }

    let private = || json!([held("ca_work", "PRIVATE", None)]);
    let told = || json!([held("ca_work", "PRIVATE", Some(OWNER))]);
    let mut slack = private();
    slack[0]["toolkit"]["slug"] = json!("slack");
    let mut expired = private();
    expired[0]["status"] = json!("EXPIRED");
    let mut disabled = private();
    disabled[0]["is_disabled"] = json!(true);
    let mut renamed = private();
    renamed[0]["state"]["val"]["displayName"] = json!("eve@work.example");
    let shared = json!([held("ca_work", "SHARED", None)]);
    let refused = [
        // Not in the project, or of another app.
        (json!([]), json!([]), None, Fault::Invalid),
        (slack, private(), None, Fault::Invalid),
        // The filter by owner finds nothing, or an answer contradicts it.
        (private(), json!([]), None, Fault::Invalid),
        (private(), json!([]), Some("minji"), Fault::Invalid),
        (told(), told(), Some("minji"), Fault::Invalid),
        // Changed since it was shown, or between the two lookups.
        (expired.clone(), expired, Some(OWNER), Fault::Conflict),
        (disabled.clone(), disabled, Some(OWNER), Fault::Conflict),
        (renamed.clone(), renamed, Some(OWNER), Fault::Conflict),
        (private(), shared, Some(OWNER), Fault::Conflict),
    ];
    for (index, (any, owned, entered, expected)) in refused.into_iter().enumerate() {
        let (mock, client) = start(&format!("import-refused-{index}")).await;
        mock.on(ACCOUNTS, 200, items(any))
            .on(ACCOUNTS, 200, items(owned));
        let fault = client.import("gmail", "ca_work", dana, entered).await.err();
        assert_eq!(fault, Some(expected), "{index}");
        assert!(!mock.calls().iter().any(|call| call == SESSIONS), "{index}");
    }

    let (mock, client) = start("import-malformed").await;
    let long = "u".repeat(MAX_USER + 1);
    for (app, id, user) in [
        ("Gmail", "ca_work", None),
        ("composio_search", "ca_work", None),
        ("gmail", "ca_work,ca_personal", None),
        ("gmail", "../ca_work", None),
        ("gmail", "ca_work", Some("")),
        ("gmail", "ca_work", Some("dana,minji")),
        ("gmail", "ca_work", Some("[\"dana\"]")),
        ("gmail", "ca_work", Some("dana\nminji")),
        (
            "gmail",
            "ca_work",
            Some("fake-project-key-import-malformed"),
        ),
        ("gmail", "ca_work", Some(long.as_str())),
    ] {
        let fault = client.import(app, id, dana, user).await.err();
        assert_eq!(fault, Some(Fault::Invalid), "{app} {id} {user:?}");
    }
    assert!(mock.calls().is_empty());
}

#[tokio::test]
async fn a_shared_connection_is_imported_only_when_a_session_may_use_it() {
    let dana = Some("dana@work.example");
    let shared = || items(json!([held("ca_work", "SHARED", Some(OWNER))]));
    let (mock, client) = start("import-shared").await;
    mock.on(ACCOUNTS, 200, shared())
        .on(SESSIONS, 201, opened(None));
    let fault = client
        .import("gmail", "ca_work", dana, Some(OWNER))
        .await
        .err();
    assert_eq!(fault, Some(Fault::Invalid), "it is not used as its owner");
    let fault = client.import("gmail", "ca_work", None, None).await.err();
    assert_eq!(fault, Some(Fault::Conflict), "another identity was shown");
    assert!(!mock.calls().iter().any(|call| call == SESSIONS));

    let (_, user) = client
        .import("gmail", "ca_work", dana, None)
        .await
        .expect("imported");
    assert_eq!(user, USER);
    let session = mock.body(SESSIONS);
    assert_eq!(session["user_id"], USER);
    assert_eq!(
        session["connected_accounts"],
        json!({ "gmail": ["ca_work"] })
    );
    assert_eq!(session["multi_account"], json!({ "enable": false }));
    mock.closed().await;

    let mut wider = opened(None);
    wider["config"]["connected_accounts"] = json!({});
    for (index, (status, answer, expected)) in [
        (400, Value::Null, Fault::Conflict),
        (403, Value::Null, Fault::Conflict),
        (503, Value::Null, Fault::Unavailable),
        (201, wider, Fault::Forbidden),
    ]
    .into_iter()
    .enumerate()
    {
        let (mock, client) = start(&format!("import-denied-{index}")).await;
        mock.on(ACCOUNTS, 200, shared())
            .on(SESSIONS, status, answer);
        let fault = client.import("gmail", "ca_work", dana, None).await.err();
        assert_eq!(fault, Some(expected), "{status}");
    }
}

#[tokio::test]
async fn an_imported_account_runs_as_the_user_it_was_imported_for() {
    let (mock, client) = start("imported-private").await;
    let mut session = opened(Some(TOOL));
    session["config"]["user_id"] = json!(OWNER);
    mock.on(
        ACCOUNTS,
        200,
        items(json!([held("ca_work", "PRIVATE", None)])),
    )
    .on(SESSIONS, 201, session)
    .on(TOOLS, 200, items(json!([tool(TOOL, "gmail")])));
    let prepared = client.prepare(&imported(OWNER), TOOL).await;
    drop(prepared.expect("prepared"));
    let owned = pairs(&[
        ("connected_account_ids", "ca_work"),
        ("account_type", "ALL"),
        ("user_ids", OWNER),
    ]);
    assert_eq!(mock.queries(ACCOUNTS), [owned]);
    let config = mock.body(SESSIONS);
    assert_eq!(config["user_id"], OWNER);
    assert_eq!(
        config["connected_accounts"],
        json!({ "gmail": ["ca_work"] })
    );
    mock.closed().await;

    // A session as anyone else is refused, also as the profile's user.
    let (mock, client) = start("imported-other").await;
    ready(&mock);
    let fault = client.prepare(&imported(OWNER), TOOL).await.err();
    assert_eq!(fault, Some(Fault::Forbidden));

    let (mock, client) = start("imported-shared").await;
    mock.on(
        ACCOUNTS,
        200,
        items(json!([held("ca_work", "SHARED", Some(OWNER))])),
    )
    .on(SESSIONS, 201, opened(None))
    .on(TOOLS, 200, items(json!([])));
    let page = client.tools(&imported(USER), None).await;
    assert_eq!(page, Ok(json!({ "tools": [] })));
    assert_eq!(mock.body(SESSIONS)["user_id"], USER);

    // No longer shared, it is its owner's alone.
    let (mock, client) = start("imported-unshared").await;
    mock.on(
        ACCOUNTS,
        200,
        items(json!([held("ca_work", "PRIVATE", None)])),
    )
    .on(ACCOUNTS, 200, items(json!([])));
    let account = imported(USER).account;
    let fault = client.inspect_account(&account).await.err();
    assert_eq!(fault, Some(Fault::Invalid));
    let fault = client.prepare(&imported(USER), TOOL).await.err();
    assert_eq!(fault, Some(Fault::Conflict));
    assert!(!mock.calls().iter().any(|call| call == SESSIONS));
}

const STATUSES: [(&str, &str); 6] = [
    ("INITIATED", "pending"),
    ("INITIALIZING", "pending"),
    ("ACTIVE", CONNECTED),
    ("FAILED", "failed"),
    ("EXPIRED", RECONNECT),
    ("REVOKED", RECONNECT),
];

#[test]
fn only_an_account_name_verifies_an_identity() {
    for (app, name, expected) in [
        ("gmail", "dana@work.example", true),
        ("googlecalendar", "dana@work.example", true),
        ("gmail", "Dana Kim", false),
        ("gmail", "Dana <dana@work.example>", false),
        ("github", "dana-kim", true),
        ("github", "Dana Kim", false),
        ("slack", "dana@work.example", false),
    ] {
        assert_eq!(unique(app, name), expected, "{app} {name}");
    }
    assert_eq!(identity("  dana@work.example "), Some("dana@work.example"));
    assert_eq!(identity(" "), None);
    assert_eq!(identity("dana\nkim"), None);
    assert_eq!(identity(&"d".repeat(MAX_IDENTITY + 1)), None);
}

#[tokio::test]
async fn linking_adds_an_account_and_hands_out_only_connect_links() {
    let (mock, client) = start("link").await;
    let link = |url: &str| {
        json!({
            "link_token": "lk_1",
            "redirect_url": url,
            "connected_account_id": "ca_new",
        })
    };
    mock.on(SESSIONS, 201, json!({ "session_id": "trs_1" }))
        .on(LINK, 201, link("https://connect.composio.dev/link/lk_1"))
        .on(
            LINK,
            201,
            link("https://connect.composio.dev.evil.example/link/lk_1"),
        )
        .on(LINK, 404, Value::Null);
    let started = client.start("gmail").await.expect("link");
    assert_eq!(started.url, "https://connect.composio.dev/link/lk_1");
    assert_eq!(started.connection_id, "ca_new");
    let config = mock.body(SESSIONS);
    assert_eq!(config["multi_account"]["enable"], true);
    assert_eq!(config["toolkits"], json!({ "enable": ["gmail"] }));
    assert_eq!(config["instant"], false);
    let body = mock.body(LINK);
    assert_eq!(body["toolkit"], "gmail");
    let first = body["alias"].clone();

    assert_eq!(client.start("gmail").await.err(), Some(Fault::Forbidden));
    assert_eq!(client.start("gmail").await.err(), Some(Fault::Invalid));
    {
        let seen = mock.seen.lock().expect("seen");
        let last = seen.iter().rfind(|seen| seen.call == LINK).expect("link");
        assert_ne!(last.body["alias"], first, "aliases never collide");
    }

    let calls = mock.calls().len();
    for app in ["", "Gmail", "gmail/../x", "composio_search"] {
        assert_eq!(client.start(app).await.err(), Some(Fault::Invalid), "{app}");
    }
    assert_eq!(mock.calls().len(), calls);
}

#[test]
fn connect_links_are_exact() {
    assert!(connect_link("https://app.composio.dev/link/lt_abc"));
    for bad in [
        "http://connect.composio.dev/link/lk_1",
        "https://connect.composio.dev:8443/link/lk_1",
        "https://user@connect.composio.dev/link/lk_1",
        "https://connect.composio.dev/link/",
        "https://connect.composio.dev/other/lk_1",
        "https://connect.composio.dev/link/lk_1#x",
        "https://backend.composio.dev/link/lk_1",
        "javascript:alert(1)",
        "",
    ] {
        assert!(!connect_link(bad), "{bad}");
    }
}

#[tokio::test]
async fn apps_need_managed_sign_in_and_skip_empty_pages() {
    let (mock, client) = start("apps").await;
    let kit = |slug: &str, name: &str, schemes: Value| {
        json!({
            "slug": slug,
            "name": name,
            "no_auth": false,
            "composio_managed_auth_schemes": schemes,
        })
    };
    let mut open = kit("weather", "Weather", json!(["OAUTH2"]));
    open["no_auth"] = json!(true);
    mock.on(
        "GET /toolkits",
        200,
        json!({
            "items": [kit("perplexityai", "Perplexity", json!([])), open],
            "next_cursor": "Mg==",
        }),
    )
    .on(
        "GET /toolkits",
        200,
        items(json!([
            kit("gmail", "Gmail", json!(["OAUTH2"])),
            kit("composio", "Composio", json!(["OAUTH2"])),
        ])),
    );
    let apps = client.apps(" mail ", None).await.expect("apps");
    assert_eq!(
        serde_json::to_value(apps).expect("apps serialize"),
        json!({ "apps": [{ "slug": "gmail", "name": "Gmail" }], "next_cursor": null })
    );
    assert_eq!(mock.query("GET /toolkits")["search"], "mail");
    assert_eq!(mock.calls().len(), 2);
    let fault = client.apps("", Some("two words")).await.err();
    assert_eq!(fault, Some(Fault::Invalid));
}

#[tokio::test]
async fn disconnecting_reports_each_step() {
    let revoked = json!({
        "revoked_tokens": ["access_token"],
        "connected_account": { "id": "ca_work", "status": "REVOKED" },
    });
    let deleted = json!({ "success": true });
    let nothing = Value::Null;
    for (index, (revoke, delete, expected, deletes)) in [
        ((200, &revoked), (200, &deleted), (true, true), true),
        ((200, &revoked), (500, &nothing), (true, false), true),
        ((200, &revoked), (404, &nothing), (true, true), true),
        ((400, &nothing), (200, &deleted), (false, true), true),
        ((409, &nothing), (200, &deleted), (false, true), true),
        ((500, &nothing), (200, &deleted), (false, false), false),
        ((404, &nothing), (200, &deleted), (false, true), false),
    ]
    .into_iter()
    .enumerate()
    {
        let (mock, client) = start(&format!("disconnect-{index}")).await;
        mock.on(REVOKE, revoke.0, revoke.1.clone())
            .on(DELETE, delete.0, delete.1.clone());
        assert_eq!(client.disconnect("ca_work").await, Ok(expected), "{index}");
        let asked = mock.calls().iter().any(|call| call == DELETE);
        assert_eq!(asked, deletes, "{index}");
    }

    let (mock, client) = start("discard").await;
    mock.on(DELETE, 200, deleted).on(DELETE, 404, Value::Null);
    assert_eq!(client.discard("ca_work").await, Ok(()));
    assert_eq!(client.discard("ca_work").await, Ok(()));
    assert_eq!(mock.calls(), [DELETE, DELETE], "discarding never revokes");
    assert_eq!(client.discard("ca/../x").await, Err(Fault::Invalid));
}

#[tokio::test]
async fn faults_tell_the_key_from_the_service() {
    let (mock, client) = start("faults").await;
    mock.on(ACCOUNTS, 200, items(json!([])))
        .on(ACCOUNTS, 401, Value::Null)
        .on(ACCOUNTS, 403, Value::Null)
        .on(ACCOUNTS, 429, Value::Null)
        .on(ACCOUNTS, 302, Value::Null)
        .on(
            ACCOUNTS,
            200,
            json!("x".repeat(crate::outbound::MAX_BODY_BYTES)),
        );
    for expected in [
        Ok(()),
        Err(Fault::Unauthorized),
        Err(Fault::Unauthorized),
        Err(Fault::Limited),
        Err(Fault::Unavailable),
        Err(Fault::Unavailable),
    ] {
        assert_eq!(client.check().await, expected);
    }
    assert_eq!(mock.calls(), [ACCOUNTS; 6]);

    let long = "k".repeat(513);
    for key in ["", "short", "two words", "quote\"d-key", long.as_str()] {
        let client = Client::new(&profile(), Zeroizing::new(key.to_owned()));
        assert_eq!(client.err(), Some(Fault::Invalid), "{key:?}");
    }
    let mut other = profile();
    other.provider = "other".to_owned();
    let client = Client::new(&other, Zeroizing::new("fake-project-key".to_owned()));
    assert_eq!(client.err(), Some(Fault::Invalid));
}
