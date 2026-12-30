use std::io::{Read as _, Write as _};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::mpsc;
use std::thread;

use tauri::async_runtime::block_on;

use super::*;
use crate::origin::EngineOrigin;
use crate::shell::Shell;

const ID: &str = "0123456789abcdef0123456789abcdef";
const OTHER_ID: &str = "fedcba9876543210fedcba9876543210";
const PAUSE: Duration = Duration::from_millis(20);

fn key() -> String {
    "ab".repeat(32)
}

fn state() -> String {
    "s".repeat(43)
}

fn challenge() -> String {
    "c".repeat(43)
}

fn cookie_pair(id: &str) -> String {
    format!("croffle_mcp_oauth_{id}={}", "k".repeat(43))
}

fn request(value: Value) -> Request {
    Request::parse(value).expect("request")
}

fn page(redirect_uri: &str) -> String {
    let mut url = Url::parse("https://auth.example.com/authorize").expect("URL");
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", "croffle")
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("state", &state())
        .append_pair("code_challenge", &challenge())
        .append_pair("code_challenge_method", "S256")
        .append_pair("resource", "https://mcp.example.com/mcp");
    url.into()
}

/// Decoded from a real authenticated binary RPC connection.
struct Received {
    method: RpcMethod,
    headers: HashMap<String, String>,
    body: Value,
    port: String,
    cookie: String,
    key: String,
}

impl Received {
    fn port(&self) -> &str {
        &self.port
    }

    fn redirect_uri(&self) -> String {
        format!("http://127.0.0.1:{}/api/mcp/oauth/callback", self.port())
    }
}

struct Reply {
    status: u32,
    cookie: String,
    body: String,
}

fn reply(status: &str, headers: &str, body: &str) -> Reply {
    Reply {
        status: status
            .split(' ')
            .next()
            .expect("status")
            .parse()
            .expect("numeric status"),
        cookie: headers
            .lines()
            .filter_map(|line| line.strip_prefix("Set-Cookie: "))
            .collect::<Vec<_>>()
            .join(","),
        body: body.to_owned(),
    }
}

/// The answer of an engine that started a sign-in or an approval.
fn started(received: &Received) -> Reply {
    let url = page(&received.redirect_uri());
    let body = if received.method == RpcMethod::Manage {
        json!({"ok": true, "private": {"url": url}})
    } else {
        json!({"url": url})
    };
    let cookie = format!(
        "Set-Cookie: {}; Path=/api/mcp/oauth/callback; Max-Age=600; HttpOnly; SameSite=Lax\r\n",
        cookie_pair(ID)
    );
    reply("200 OK", &cookie, &body.to_string())
}

/// An engine that starts every sign-in and answers its callback with
/// `finish`.
fn working(finish: Reply) -> impl Fn(&Received) -> Reply + Send + 'static {
    move |received| {
        if received.method == RpcMethod::McpOauthNativeComplete {
            Reply {
                status: finish.status,
                cookie: finish.cookie.clone(),
                body: finish.body.clone(),
            }
        } else {
            started(received)
        }
    }
}

fn done() -> Reply {
    reply("200 OK", "", r#"{"ok":true}"#)
}

/// A loopback engine, a window that shows it, and the sign-ins there.
struct Fixture {
    shell: Shell,
    session: Session,
    sign_ins: SignIns,
    requests: mpsc::Receiver<Received>,
}

impl Fixture {
    fn new(answer: impl Fn(&Received) -> Reply + Send + 'static) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind");
        let address = listener.local_addr().expect("address");
        let (sender, requests) = mpsc::channel();
        thread::spawn(move || {
            for stream in listener.incoming() {
                crate::rpc::testing::serve(stream.expect("accept"), |request| {
                    let received = Received {
                        method: RpcMethod::try_from(request.meta.method).expect("method"),
                        headers: request.headers,
                        body: serde_json::from_slice(&request.body).unwrap_or_default(),
                        port: request.meta.port.to_string(),
                        cookie: request.meta.cookie,
                        key: request.key,
                    };
                    let response = answer(&received);
                    let _ = sender.send(received);
                    (response.status != 0).then(|| {
                        (
                            croffle_proto::v1::RpcReply {
                                status: response.status,
                                cookie: response.cookie,
                                ..Default::default()
                            },
                            response.body.into_bytes(),
                        )
                    })
                });
            }
        });
        let shell = Shell::launcher(None, None, None);
        let attempt = shell.attempt().expect("attempt");
        let origin = EngineOrigin::parse(&format!("http://{address}")).expect("origin");
        let session = shell
            .open(attempt, origin, false, |_| true)
            .expect("session");
        Self {
            shell,
            session,
            sign_ins: SignIns::default(),
            requests,
        }
    }

    /// Starts with `value` and a browser that opens if `opens`. Returns the
    /// result and the pages the browser got.
    fn start(&self, value: Value, opens: bool) -> (Result<(), &'static str>, Vec<Url>) {
        let request = request(value);
        let sign_in = self.sign_ins.begin(request.id()).expect("begin");
        let mut opened = Vec::new();
        let result = block_on(sign_in.start(
            self.session.clone(),
            Zeroizing::new(key()),
            request,
            |page| {
                opened.push(page);
                std::future::ready(opens)
            },
        ));
        (result, opened)
    }

    /// Starts a sign-in to [`ID`] and returns its callback port.
    fn waiting(&self) -> u16 {
        assert_eq!(self.start(json!({"id": ID}), true).0, Ok(()));
        self.received().port().parse().expect("port")
    }

    fn received(&self) -> Received {
        self.requests
            .recv_timeout(Duration::from_secs(10))
            .expect("request to the engine")
    }

    /// Waits until the sign-in on `port`, the only one, is gone.
    fn assert_ends(&self, port: u16) {
        assert_closes(port);
        eventually("the sign-in ends", || self.sign_ins.lock().is_empty());
    }

    fn assert_no_request(&self) {
        assert!(self.requests.try_recv().is_err(), "the engine got nothing");
    }
}

/// What the browser gets for `request`.
fn browse(port: u16, request: &str) -> String {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).expect("connect");
    stream.write_all(request.as_bytes()).expect("send");
    let mut response = String::new();
    // An error after a refusal that came before the end of the request.
    let _ = stream.read_to_string(&mut response);
    response
}

fn get(port: u16, target: &str) -> String {
    browse(
        port,
        &format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"),
    )
}

fn answered(port: u16) -> String {
    get(
        port,
        &format!("{}?code=the%2Fcode&state={}", callback::PATH, state()),
    )
}

fn eventually(what: &str, condition: impl Fn() -> bool) {
    let met = (0..500).any(|_| {
        thread::sleep(PAUSE);
        condition()
    });
    assert!(met, "{what}");
}

/// Waits until nothing listens on `port` anymore.
fn assert_closes(port: u16) {
    eventually("the port closes", || {
        TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err()
    });
}

#[test]
fn requests_take_only_the_documented_fields() {
    let approval = request(json!({"id": ID, "approval_id": "9223372036854775807"}));
    assert_eq!((approval.id(), approval.method), (ID, RpcMethod::Manage));
    assert_eq!(
        serde_json::from_slice::<Value>(&approval.body).ok(),
        Some(json!({"action": "approve", "approval_id": i64::MAX, "values": {}}))
    );
    let start = request(json!({"id": ID, "client_id": "app", "scope": "a b"}));
    assert_eq!(start.method, RpcMethod::McpOauthChange);
    assert_eq!(
        serde_json::from_slice::<Value>(&start.body).ok(),
        Some(json!({"op": "start", "id": ID, "client_id": "app", "scope": "a b"}))
    );
    for refused in [
        json!(null),
        json!({}),
        json!({"id": ""}),
        json!({"id": ID.to_uppercase()}),
        json!({"id": format!("{ID}0")}),
        json!({"id": 1}),
        json!({"id": ID, "approval_id": 1}),
        json!({"id": ID, "approval_id": ""}),
        json!({"id": ID, "approval_id": "0"}),
        json!({"id": ID, "approval_id": "-1"}),
        json!({"id": ID, "approval_id": "+1"}),
        json!({"id": ID, "approval_id": "01"}),
        json!({"id": ID, "approval_id": "1.0"}),
        json!({"id": ID, "approval_id": "9223372036854775808"}),
        json!({"id": ID, "approval_id": "1", "client_id": "app"}),
        json!({"id": ID, "approval_id": "1", "scope": "a"}),
        json!({"id": ID, "url": "https://example.com/"}),
        json!({"id": ID, "port": 8080}),
        json!({"id": ID, "scope": "a".repeat(MAX_REQUEST_BYTES)}),
    ] {
        assert!(Request::parse(refused.clone()).is_none(), "{refused}");
    }
}

#[test]
fn only_an_https_page_for_this_callback_opens() {
    const REDIRECT: &str = "http://127.0.0.1:50000/api/mcp/oauth/callback";
    let good = page(REDIRECT);
    let (opened, found) = sign_in_page(&good, REDIRECT).expect("page");
    assert_eq!((opened.as_str(), found.as_str()), (&*good, &*state()));
    assert!(sign_in_page(&good, "http://127.0.0.1:50001/api/mcp/oauth/callback").is_none());
    let (state, challenge) = (state(), challenge());
    for (from, to) in [
        ("https://", "http://"),
        ("https://", "file://"),
        ("https://auth", "https://user@auth"),
        ("https://auth", "https://:secret@auth"),
        ("&state=", "&other="),
        (&*state, "short"),
        ("&state=", "&state=x&state="),
        ("&code_challenge=", "&other="),
        (&*challenge, "short"),
        ("=S256", "=plain"),
        ("type=code", "type=token"),
        ("&client_id=croffle", ""),
        ("&client_id=croffle", "&client_id="),
        (
            "&redirect_uri=",
            "&redirect_uri=https%3A%2F%2Fexample.com&redirect_uri=",
        ),
        ("&resource=", "#"),
    ] {
        let bad = good.replacen(from, to, 1);
        assert_ne!(bad, good, "{from}");
        assert!(sign_in_page(&bad, REDIRECT).is_none(), "{bad}");
    }
}

#[test]
fn the_browsers_answer_reaches_the_engine_once() {
    for (value, method, body) in [
        (
            json!({"id": ID, "client_id": "app"}),
            RpcMethod::McpOauthChange,
            json!({"op": "start", "id": ID, "client_id": "app"}),
        ),
        (
            json!({"id": ID, "approval_id": "42"}),
            RpcMethod::Manage,
            json!({"action": "approve", "approval_id": 42, "values": {}}),
        ),
    ] {
        let fixture = Fixture::new(working(done()));
        let (result, opened) = fixture.start(value, true);
        assert_eq!(result, Ok(()));
        let start = fixture.received();
        assert_eq!((start.method, &start.body), (method, &body));
        assert!(start.cookie.is_empty());
        let [opened] = &opened[..] else {
            panic!("one page");
        };
        assert_eq!(opened.as_str(), page(&start.redirect_uri()));
        let port = start.port().parse().expect("port");

        // None of these may end the sign-in or reach the engine.
        let state = state();
        let host = format!("Host: 127.0.0.1:{port}\r\n");
        let target = format!("{}?code=c&state={state}", callback::PATH);
        for (request, status) in [
            (format!("POST {target} HTTP/1.1\r\n{host}\r\n"), "405"),
            (format!("HEAD {target} HTTP/1.1\r\n{host}\r\n"), "405"),
            (format!("GET /?code=c HTTP/1.1\r\n{host}\r\n"), "404"),
            (format!("GET /connected HTTP/1.1\r\n{host}\r\n"), "404"),
            (
                format!("GET {target} HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n"),
                "400",
            ),
            (format!("GET {target}x HTTP/1.1\r\n{host}\r\n"), "400"),
            (format!("GET {target} HTTP/1.1\r\n{host}\r\nmore"), "400"),
            ("\r\n\r\n".to_owned(), "400"),
            (
                format!("GET / HTTP/1.1\r\nX: {}", "x".repeat(32 * 1024 - 19)),
                "431",
            ),
        ] {
            let response = browse(port, &request);
            assert!(
                response.starts_with(&format!("HTTP/1.1 {status} ")),
                "{request:.80}: {response}"
            );
            assert!(!response.contains(&state));
        }
        fixture.assert_no_request();

        // Browsers open connections that they do not use.
        let _idle = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).expect("connect");
        let response = answered(port);
        assert!(response.starts_with("HTTP/1.1 303 See Other\r\nLocation: /connected\r\n"));
        assert!(!response.contains(&state) && !response.contains("code="));
        let finish = fixture.received();
        assert_eq!(finish.method, RpcMethod::McpOauthNativeComplete);
        assert_eq!(
            finish.body,
            json!({"query": format!("code=the%2Fcode&state={state}")})
        );
        assert_eq!(finish.cookie, cookie_pair(ID));
        assert_eq!(finish.port(), start.port());
        for request in [&start, &finish] {
            assert_eq!(request.key, key());
            assert!(!request.headers.contains_key("authorization"));
            assert!(!request.headers.contains_key("cookie"));
            assert!(!request.headers.contains_key("origin"));
            assert!(!request.headers.contains_key("sec-fetch-site"));
        }

        // The answer counts once, and its page has no trace of it.
        assert!(answered(port).starts_with("HTTP/1.1 404 "));
        let closing = get(port, "/connected");
        assert!(closing.starts_with("HTTP/1.1 200 OK\r\n"), "{closing}");
        assert!(closing.contains("is connected"));
        for header in [
            "Cache-Control: no-store\r\n",
            "Referrer-Policy: no-referrer\r\n",
        ] {
            assert!(response.contains(header) && closing.contains(header));
        }
        fixture.assert_ends(port);
        fixture.assert_no_request();
    }
}

#[test]
fn a_sign_in_that_the_engine_does_not_finish_has_failed() {
    for finish in [
        reply("503 Unavailable", "", r#"{"ok":true}"#),
        reply("200 OK", "", r#"{"ok":false}"#),
        reply("303 See Other", "", ""),
        Reply {
            status: 0,
            cookie: String::new(),
            body: String::new(),
        },
    ] {
        let fixture = Fixture::new(working(finish));
        let port = fixture.waiting();
        assert!(answered(port).contains("\r\nLocation: /failed\r\n"));
        assert!(get(port, "/failed").contains("did not finish"));
        fixture.received();
        fixture.assert_ends(port);
        fixture.assert_no_request();
    }
}

#[test]
fn nothing_opens_unless_the_engine_started_this_sign_in() {
    let url = |received: &Received| json!({"url": page(&received.redirect_uri())}).to_string();
    let set = |id: &str| format!("Set-Cookie: {}\r\n", cookie_pair(id));
    type Answer = Box<dyn Fn(&Received) -> Reply + Send>;
    let refused = |status: &'static str, code: &'static str| -> Answer {
        Box::new(move |_| reply(status, "", &json!({"error": code}).to_string()))
    };
    let cases: Vec<(Answer, &str)> = vec![
        (refused("403 Forbidden", "forbidden"), FORBIDDEN),
        (refused("401 Unauthorized", "unauthorized"), UNAUTHORIZED),
        (refused("409 Conflict", "conflict"), CONFLICT),
        (refused("404 Not Found", "not_found"), "not_found"),
        (refused("500 Error", "secret detail"), UNAVAILABLE),
        // No cookie, or that of another server's sign-in.
        (
            Box::new(move |seen| reply("200 OK", "", &url(seen))),
            UNAVAILABLE,
        ),
        (
            Box::new(move |seen| reply("200 OK", &set(OTHER_ID), &url(seen))),
            UNAVAILABLE,
        ),
        (
            Box::new(move |seen| reply("200 OK", &set(ID).repeat(2), &url(seen))),
            UNAVAILABLE,
        ),
        // Another approval than one for a sign-in.
        (
            Box::new(|_| reply("200 OK", "", r#"{"ok":true}"#)),
            UNAVAILABLE,
        ),
        // The callback of a browser at the engine.
        (
            Box::new(move |_| {
                let page = page("http://127.0.0.1:8080/api/mcp/oauth/callback");
                reply("200 OK", &set(ID), &json!({"url": page}).to_string())
            }),
            UNAVAILABLE,
        ),
        (
            Box::new(|_| reply("307 Moved", "Location: /api/mcp/oauth\r\n", "")),
            UNAVAILABLE,
        ),
        (
            Box::new(move |seen| {
                let padding = "a".repeat(MAX_ANSWER_BYTES);
                let body = json!({"url": page(&seen.redirect_uri()), "padding": padding});
                reply("200 OK", &set(ID), &body.to_string())
            }),
            UNAVAILABLE,
        ),
    ];
    for (index, (answer, code)) in cases.into_iter().enumerate() {
        let fixture = Fixture::new(answer);
        let (result, opened) = fixture.start(json!({"id": ID}), true);
        assert_eq!(result, Err(code), "case {index}");
        assert!(opened.is_empty(), "case {index}");
        let port = fixture.received().port().parse().expect("port");
        fixture.assert_ends(port);
        fixture.assert_no_request();
    }
}

#[test]
fn a_browser_that_does_not_open_ends_the_sign_in() {
    let fixture = Fixture::new(working(done()));
    let (result, opened) = fixture.start(json!({"id": ID}), false);
    assert_eq!((result, opened.len()), (Err(OPEN_FAILED), 1));
    fixture.assert_ends(fixture.received().port().parse().expect("port"));
    fixture.assert_no_request();
}

#[test]
fn an_ended_sign_in_sends_nothing_to_any_engine() {
    type End = fn(&Fixture);
    let ends: [(&str, End); 3] = [
        ("cancelled", |fixture| fixture.sign_ins.cancel(ID)),
        ("key cleared", |fixture| fixture.sign_ins.cancel_all()),
        ("engine left", |fixture| {
            assert!(fixture.shell.leave(&fixture.session, None));
        }),
    ];
    for (case, end) in ends {
        let fixture = Fixture::new(working(done()));
        let port = fixture.waiting();
        fixture.sign_ins.cancel(OTHER_ID);
        assert!(get(port, "/").starts_with("HTTP/1.1 404 "), "{case}");
        end(&fixture);
        fixture.assert_ends(port);
        fixture.assert_no_request();
    }
}

#[test]
fn leaving_the_engine_or_cancelling_stops_a_start() {
    let fixture = Fixture::new(working(done()));
    let begin = || fixture.sign_ins.begin(ID).expect("begin");
    let start = |sign_in: SignIn| {
        block_on(sign_in.start(
            fixture.session.clone(),
            Zeroizing::new(key()),
            request(json!({"id": ID})),
            |_| std::future::ready(true),
        ))
    };
    let replaced = begin();
    let sign_in = begin();
    assert_eq!(start(replaced), Err(CONFLICT));
    // The end of the earlier one leaves the later one alone.
    assert!(sign_in.current.has_changed().is_ok());
    fixture.sign_ins.cancel(ID);
    assert_eq!(start(sign_in), Err(CONFLICT));
    let sign_in = begin();
    assert!(fixture.shell.leave(&fixture.session, None));
    assert_eq!(start(sign_in), Err(FORBIDDEN));
    fixture.assert_no_request();
}

#[test]
fn a_second_sign_in_replaces_the_first() {
    let fixture = Fixture::new(working(done()));
    let first = fixture.waiting();
    let second = fixture.waiting();
    assert_ne!(first, second);
    assert_closes(first);
    fixture.assert_no_request();
    assert!(answered(second).contains("\r\nLocation: /connected\r\n"));
    assert_eq!(fixture.received().port(), second.to_string());
}

#[test]
fn sign_ins_are_bounded() {
    let sign_ins = SignIns::default();
    let held: Vec<_> = (0..MAX_SIGN_INS)
        .map(|index| sign_ins.begin(&format!("{index:032x}")).expect("begin"))
        .collect();
    assert_eq!(sign_ins.begin(ID).err(), Some(LIMITED));
    // Another one for a server that has one replaces it.
    assert!(sign_ins.begin(&held[0].id).is_ok());
    drop(held);
    assert!(sign_ins.lock().is_empty());
}
