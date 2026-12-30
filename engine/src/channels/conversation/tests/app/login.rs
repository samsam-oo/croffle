//! The sign-in to an MCP server that a message in a channel asked for: the
//! answer waits while the person signs in on a paired device and goes on in
//! the same run, with the account only if that very sign-in connected. The
//! provider is a loopback one. The engine reads its list of private MCP
//! endpoints and its key once per process, so the test runs itself again as
//! a child process with them set.

use std::os::unix::fs::DirBuilderExt;

use axum::http::HeaderMap;
use axum::response::Response;

use super::*;
use crate::{ai, secrets};

/// Set, with the provider's base URL, only for the child process.
const BASE: &str = "CROFFLE_TEST_CHANNEL_LOGIN_BASE";
/// Longest run of the child process.
const CHILD_WAIT: Duration = Duration::from_secs(120);
/// Where the native app would wait for the redirect; nothing listens there.
const APP_PORT: u32 = 47321;
const CODE: &str = "offline-mock-code";
const ACCESS: &str = "offline-mock-access";
const SIGNED_IN: &str = r#"{"status":"connected"}"#;

/// The authorization server at `base` and an MCP server that answers only
/// with the token it gives for [`CODE`].
async fn provider(
    State(base): State<String>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let answer = |status: StatusCode, body: Value| {
        let json = [(header::CONTENT_TYPE, "application/json")];
        (status, json, body.to_string()).into_response()
    };
    let signed_in = headers
        .get(header::AUTHORIZATION)
        .is_some_and(|value| *value == format!("Bearer {ACCESS}"));
    match (method.as_str(), uri.path()) {
        ("GET", "/.well-known/oauth-protected-resource/mcp") => answer(
            StatusCode::OK,
            json!({ "resource": format!("{base}/mcp"), "authorization_servers": [base] }),
        ),
        ("GET", "/.well-known/oauth-authorization-server") => answer(
            StatusCode::OK,
            json!({
                "issuer": base,
                "authorization_endpoint": format!("{base}/authorize"),
                "token_endpoint": format!("{base}/token"),
                "registration_endpoint": format!("{base}/register"),
                "response_types_supported": ["code"],
                "code_challenge_methods_supported": ["S256"],
                "token_endpoint_auth_methods_supported": ["none"],
            }),
        ),
        ("POST", "/register") => answer(
            StatusCode::CREATED,
            json!({ "client_id": "offline-mock-client" }),
        ),
        ("POST", "/token")
            if url::form_urlencoded::parse(&body)
                .any(|(name, value)| name == "code" && value == CODE) =>
        {
            answer(
                StatusCode::OK,
                json!({ "access_token": ACCESS, "token_type": "Bearer", "expires_in": 3600 }),
            )
        }
        ("POST", "/mcp") if signed_in => {
            let message: Value = serde_json::from_slice(&body).expect("a JSON-RPC message");
            let result = match message["method"].as_str() {
                Some("initialize") => json!({
                    "protocolVersion": message["params"]["protocolVersion"],
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "mock", "version": "1.0.0" },
                }),
                Some("tools/call") => used(),
                _ => return StatusCode::ACCEPTED.into_response(),
            };
            let reply = json!({ "jsonrpc": "2.0", "id": message["id"], "result": result });
            answer(StatusCode::OK, reply)
        }
        (_, "/mcp") => StatusCode::UNAUTHORIZED.into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

/// What a tool of the MCP server answers whoever is signed in.
fn used() -> Value {
    json!({ "isError": false, "content": [{ "type": "text", "text": "signed in" }] })
}

/// A sign-in that the native app started: the state and the cookie of its
/// flow.
struct Started {
    state: String,
    cookie: String,
}

impl Person {
    /// Approves the sign-in that waits, in the native app.
    async fn sign_in(&self, live: &Live) -> Started {
        let (id, action, state) = approvals(live).await.pop().expect("a sign-in to open");
        assert_eq!(
            (action.as_str(), state.as_str()),
            ("/manage change_mcp_oauth", "pending")
        );
        let body = json!({ "approval_id": id, "action": "approve", "values": {} });
        let response = self
            .send(
                RpcInvoke {
                    method: RpcMethod::Manage as i32,
                    port: APP_PORT,
                    ..RpcInvoke::default()
                },
                &body,
            )
            .await;
        assert_eq!(response.status, 200, "{}", response.body);
        assert!(!response.cookie.is_empty(), "a native flow cookie");
        let cookie = response
            .cookie
            .split(';')
            .next()
            .expect("its pair")
            .to_owned();
        let answer = response.body;
        let url = answer["private"]["url"].as_str().expect("the link");
        let url = Url::parse(url).expect("a URL");
        let state = url
            .query_pairs()
            .find(|(name, _)| name == "state")
            .map(|(_, state)| state.into_owned())
            .expect("a state");
        Started { state, cookie }
    }

    /// Hands in the redirect with `query` as the native app; answers the
    /// status.
    async fn redirect(&self, started: &Started, query: &str) -> u16 {
        let body = json!({ "query": query });
        self.send(
            RpcInvoke {
                method: RpcMethod::McpOauthNativeComplete as i32,
                port: APP_PORT,
                cookie: started.cookie.clone(),
                ..RpcInvoke::default()
            },
            &body,
        )
        .await
        .status
    }
}

/// How the person ends a sign-in.
#[derive(Clone, Copy)]
enum End {
    Denies,
    Cancels,
    Connects,
    /// Connects a server that was taken from the bot meanwhile: signed in, as
    /// from the app, but not for this bot.
    Unassigns,
}

async fn sign_ins(base: &str) {
    // Before there is a connection, whose secrets would need an older key.
    let fresh = Database::create().await;
    secrets::initialize(&fresh.pool).await.expect("a key");
    fresh.drop().await;
    let live = with_automatic_setup(true).await;
    let person = Person::of(&live).await;
    let add = json!({
        "op": "add", "name": "Notes", "url": format!("{base}/mcp"),
        "bot_ids": [live.c.config.owner],
    });
    let listed = person.post(RpcMethod::McpChange, &add).await;
    let id = listed["servers"][0]["id"].as_str().expect("an ID");
    let start = json!({ "op": "change_mcp_oauth", "body": { "op": "start", "id": id } });
    let start = format!("/manage {start}");
    let call = json!({ "op": "call", "id": id, "name": "whoami", "arguments": {} });
    let call = format!("/mcp {call}");
    live.look_up(&[&start, &call]);

    for (runs, (message, end, expected)) in [
        ("600", End::Denies, Err("unavailable")),
        ("601", End::Cancels, Err("conflict")),
        ("602", End::Connects, Ok(SIGNED_IN)),
        ("603", End::Unassigns, Ok(SIGNED_IN)),
    ]
    .into_iter()
    .enumerate()
    {
        let posts = format!("channels/{message}/messages");
        let before = live.replies().len();
        let ending = async {
            live.fake.until(&posts, 1).await;
            let started = person.sign_in(&live).await;
            let redirect = |state: &str| format!("code={CODE}&state={state}&iss={base}");
            let stray = redirect(&"A".repeat(started.state.len()));
            assert_eq!(person.redirect(&started, &stray).await, 403);
            // Longer than the turn takes between two looks at its call.
            sleep(Duration::from_millis(1200)).await;
            assert_eq!(live.replies().len(), before, "the AI still waits");
            match end {
                End::Denies => {
                    let denied = format!("error=access_denied&state={}", started.state);
                    assert_eq!(person.redirect(&started, &denied).await, 503);
                }
                End::Cancels => {
                    let cancel = json!({ "op": "cancel", "id": id });
                    person.post(RpcMethod::McpOauthChange, &cancel).await;
                }
                End::Connects | End::Unassigns => {
                    if matches!(end, End::Unassigns) {
                        let assign = json!({ "op": "assign", "id": id, "bot_ids": [] });
                        person.post(RpcMethod::McpChange, &assign).await;
                    }
                    let agreed = redirect(&started.state);
                    assert_eq!(person.redirect(&started, &agreed).await, 200);
                }
            }
        };
        let asked = connect_request(message);
        let ((), answered) = tokio::join!(ending, live.process(&live.state, &asked));
        answered.expect("answer");

        let replies = live.replies();
        let [signed_in, called] = &replies[before..] else {
            panic!("one reply to each call: {replies:?}");
        };
        let expected = expected.map(str::to_owned).map_err(str::to_owned);
        assert_eq!(*signed_in, expected, "{message}");
        // The same run goes on, and only now with the account.
        match end {
            End::Connects => {
                let called = called.as_deref().expect("the server's answer");
                let called: Value = serde_json::from_str(called).expect("JSON");
                assert_eq!(called, used());
            }
            End::Unassigns => assert_eq!(*called, Err("invalid".to_owned())),
            End::Denies | End::Cancels => {
                assert!(called.is_err(), "{message}: {called:?}");
            }
        }
        assert_eq!(live.asked().len(), runs + 1, "no further prompt");
        let posted: Vec<String> = live
            .calls()
            .into_iter()
            .filter(|(method, _)| *method == posts)
            .map(|(_, body)| body["content"].as_str().expect("text").to_owned())
            .collect();
        let [notice, answer] = posted.as_slice() else {
            panic!("one notice and the answer: {posted:?}");
        };
        assert!(notice.contains("Croffle 앱"), "{notice}");
        assert_eq!(answer, "Done.");
    }
    live.db.drop().await;
}

#[tokio::test]
async fn a_channel_answer_waits_for_the_sign_in_and_goes_on_with_it() {
    if let Ok(base) = std::env::var(BASE) {
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::DEBUG)
            .init();
        return sign_ins(&base).await;
    }
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    tokio::spawn(server::serve(
        listener,
        Router::new().fallback(provider).with_state(base.clone()),
        IngressPolicy::default(),
        std::future::pending(),
    ));
    let endpoints = [
        "",
        "/mcp",
        "/.well-known/oauth-protected-resource/mcp",
        "/.well-known/oauth-authorization-server",
        "/authorize",
        "/token",
        "/register",
    ]
    .map(|path| format!("{base}{path}"))
    .join(",");

    // Holds the AI home and, beside it, the generated key.
    let area = tempfile::tempdir().expect("temp dir");
    let home = area.path().join("ai");
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&home)
        .expect("private AI home");
    let (_, module) = module_path!().split_once("::").expect("crate prefix");
    let test = format!("{module}::a_channel_answer_waits_for_the_sign_in_and_goes_on_with_it");
    let mut command = tokio::process::Command::new(std::env::current_exe().expect("test binary"));
    for (name, _) in std::env::vars_os() {
        if name.as_encoded_bytes().starts_with(b"CROFFLE_") {
            command.env_remove(name);
        }
    }
    command
        .args([test.as_str(), "--exact", "--nocapture", "--test-threads=1"])
        .env(BASE, &base)
        .env("CROFFLE_MCP_ENDPOINTS", endpoints)
        .env(ai::HOME, &home)
        .kill_on_drop(true);
    let output = timeout(CHILD_WAIT, command.output())
        .await
        .expect("child test ends in time")
        .expect("run child test");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && stdout.contains("test result: ok. 1 passed"),
        "child test failed:\n{stdout}\n{stderr}"
    );
    for secret in [CODE, ACCESS] {
        assert!(
            !stdout.contains(secret) && !stderr.contains(secret),
            "secret logged"
        );
    }
}
