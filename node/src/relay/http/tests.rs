use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;
use tokio::time::{Duration, timeout};

use super::super::Error;
use super::{Events, MAX_MESSAGE, Session, allowed, listed};

/// Longest wait for something that should already be happening.
const PATIENCE: Duration = Duration::from_secs(10);

/// One HTTP request the server saw: its lowercased head and its JSON body.
struct Seen {
    head: String,
    body: Value,
}

impl Seen {
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().skip(1).find_map(|line| {
            let (found, value) = line.split_once(':')?;
            (found == name).then(|| value.trim())
        })
    }
}

async fn receive(stream: &mut TcpStream) -> Seen {
    let mut raw = Vec::new();
    let split = loop {
        if let Some(split) = raw.windows(4).position(|end| end == b"\r\n\r\n") {
            break split;
        }
        assert_ne!(stream.read_buf(&mut raw).await.expect("read"), 0);
    };
    let mut seen = Seen {
        head: String::from_utf8_lossy(&raw[..split]).to_ascii_lowercase(),
        body: Value::Null,
    };
    let length = seen
        .header("content-length")
        .map_or(0, |length| length.parse().expect("length"));
    let mut body = raw.split_off(split + 4);
    while body.len() < length {
        assert_ne!(stream.read_buf(&mut body).await.expect("read"), 0);
    }
    if length > 0 {
        seen.body = serde_json::from_slice(&body).expect("JSON body");
    }
    seen
}

/// Answers one connection with each of `answers` in turn. The connections
/// stay open until the end, so no answer may depend on one closing.
async fn serve(answers: Vec<String>) -> (u16, JoinHandle<Vec<Seen>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("address").port();
    let server = tokio::spawn(async move {
        let mut open = Vec::new();
        let mut seen = Vec::new();
        for answer in answers {
            let (mut stream, _) = listener.accept().await.expect("accept");
            seen.push(receive(&mut stream).await);
            // The client may hang up on an answer it refuses.
            let _ = stream.write_all(answer.as_bytes()).await;
            open.push(stream);
        }
        seen
    });
    (port, server)
}

async fn finished(server: JoinHandle<Vec<Seen>>) -> Vec<Seen> {
    timeout(PATIENCE, server)
        .await
        .expect("every expected request arrives")
        .expect("server")
}

fn answer(status: &str, headers: &str, body: &str) -> String {
    let length = body.len();
    format!("HTTP/1.1 {status}\r\n{headers}Content-Length: {length}\r\n\r\n{body}")
}

fn json_answer(headers: &str, body: &Value) -> String {
    let headers = format!("Content-Type: application/json\r\n{headers}");
    answer("200 OK", &headers, &body.to_string())
}

/// An event stream without a length: it has no end while the server lives.
fn events(headers: &str, body: &str) -> String {
    format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n{headers}\r\n{body}")
}

fn initialized(version: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "result": {
        "protocolVersion": version,
        "capabilities": {"tools": {}},
        "serverInfo": {"name": "fake", "version": "1"},
    }})
}

fn accepted() -> String {
    answer("202 Accepted", "", "")
}

#[tokio::test]
async fn a_streaming_server_with_a_session_is_used_and_ended() {
    let hello = initialized("2025-06-18");
    let (port, server) = serve(vec![
        events(
            "mcp-session-id: s-1\r\n",
            &format!("event: message\ndata: {hello}\n\n"),
        ),
        accepted(),
        events(
            "",
            concat!(
                ": keep-alive\n\n",
                "event: message\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}\n\n",
                "event: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":\"p\",\"method\":\"ping\"}\n\n",
                "event: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":2,\n",
                "data: \"result\":{\"tools\":[{\"name\":\"get_code\"}]}}\n\n",
            ),
        ),
        accepted(),
        accepted(),
    ])
    .await;

    let session = Session::open(&format!("http://localhost:{port}/mcp"))
        .await
        .expect("handshake");
    let result = session
        .request("tools/list", json!({}))
        .await
        .expect("tools");
    assert_eq!(result, json!({"tools": [{"name": "get_code"}]}));

    let seen = finished(server).await;
    let [first, second, list, pong, end] = &seen[..] else {
        panic!("five requests");
    };
    assert!(first.head.starts_with("post /mcp http/1.1\r\n"));
    assert_eq!(
        first.header("host"),
        Some(format!("localhost:{port}").as_str())
    );
    assert_eq!(
        first.header("accept"),
        Some("application/json, text/event-stream")
    );
    assert_eq!(first.header("mcp-session-id"), None);
    assert_eq!(first.body["method"], "initialize");
    assert_eq!(second.body["method"], "notifications/initialized");
    assert_eq!(list.body["method"], "tools/list");
    assert_eq!(
        pong.body,
        json!({"jsonrpc": "2.0", "id": "p", "result": {}})
    );
    assert!(end.head.starts_with("delete /mcp http/1.1\r\n"));
    for later in [second, list, pong, end] {
        assert_eq!(later.header("mcp-session-id"), Some("s-1"));
        assert_eq!(later.header("mcp-protocol-version"), Some("2025-06-18"));
    }
    for request in &seen {
        assert_eq!(request.header("authorization"), None);
        assert_eq!(request.header("cookie"), None);
    }
}

#[tokio::test]
async fn a_json_server_without_a_session_answers_a_call() {
    let (port, server) = serve(vec![
        json_answer("", &initialized("2025-03-26")),
        accepted(),
        json_answer(
            "",
            &json!({"jsonrpc": "2.0", "id": 2, "result": {"content": []}}),
        ),
    ])
    .await;
    let session = Session::open(&format!("http://127.0.0.1:{port}/"))
        .await
        .expect("handshake");
    let params = json!({"name": "get_code", "arguments": {"node": "1:2"}});
    let result = session
        .request("tools/call", params.clone())
        .await
        .expect("call");
    assert_eq!(result, json!({"content": []}));
    let seen = finished(server).await;
    assert_eq!(seen[2].body["params"], params);
    assert_eq!(seen[2].header("mcp-session-id"), None);
    assert_eq!(seen[2].header("mcp-protocol-version"), Some("2025-03-26"));
}

#[tokio::test]
async fn an_unused_or_refused_session_is_still_ended() {
    let id = "Mcp-Session-Id: s-2\r\n";
    let (port, server) = serve(vec![
        json_answer(id, &initialized("2025-11-25")),
        accepted(),
        accepted(),
    ])
    .await;
    let session = Session::open(&format!("http://127.0.0.1:{port}/mcp"))
        .await
        .expect("handshake");
    drop(session);
    let seen = finished(server).await;
    assert!(seen[2].head.starts_with("delete "));

    let (port, server) = serve(vec![
        json_answer(id, &initialized("1999-01-01")),
        accepted(),
    ])
    .await;
    let refused = Session::open(&format!("http://127.0.0.1:{port}/mcp")).await;
    assert!(matches!(refused, Err(Error::Unavailable)));
    let seen = finished(server).await;
    assert!(seen[1].head.starts_with("delete "));
    assert_eq!(seen[1].header("mcp-session-id"), Some("s-2"));
}

#[tokio::test]
async fn a_redirect_is_not_followed() {
    let other = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let target = other.local_addr().expect("address");
    for status in ["302 Found", "307 Temporary Redirect"] {
        let location = format!("Location: http://{target}/mcp\r\n");
        let (port, server) = serve(vec![answer(status, &location, "")]).await;
        let refused = Session::open(&format!("http://127.0.0.1:{port}/mcp")).await;
        assert!(matches!(refused, Err(Error::Unavailable)));
        finished(server).await;
    }
    let followed = timeout(Duration::from_millis(100), other.accept()).await;
    assert!(followed.is_err(), "the redirect target was contacted");
}

#[tokio::test]
async fn a_refusing_or_broken_server_has_a_fixed_error() {
    let large = json!({"jsonrpc": "2.0", "id": 1, "result": "x".repeat(MAX_MESSAGE)});
    let cases = [
        (answer("401 Unauthorized", "", ""), Error::Unauthorized),
        (answer("403 Forbidden", "", ""), Error::Unauthorized),
        (answer("429 Too Many Requests", "", ""), Error::Limited),
        (answer("404 Not Found", "", ""), Error::Unavailable),
        (accepted(), Error::Unavailable),
        (
            answer("200 OK", "Content-Type: text/html\r\n", "<html>"),
            Error::Unavailable,
        ),
        (json_answer("", &large), Error::Unavailable),
        (
            events("", &format!("data: {large}\n\n")),
            Error::Unavailable,
        ),
    ];
    for (reply, expected) in cases {
        let shown = reply[..60.min(reply.len())].to_owned();
        let (port, server) = serve(vec![reply]).await;
        let opened = timeout(
            PATIENCE,
            Session::open(&format!("http://127.0.0.1:{port}/mcp")),
        )
        .await
        .expect("an answer in time");
        let error = opened.err().expect("refused");
        assert_eq!(error, expected, "{shown}");
        finished(server).await;
    }
}

#[test]
fn only_loopback_and_listed_endpoints_are_allowed() {
    let list = listed(
        "https://tools.example.com/mcp,http://10.0.0.5:8080/mcp, https://spaced.example.com/mcp,\
         https://query.example.com/mcp?a=1",
    );
    for url in [
        "http://127.0.0.1:3845/mcp",
        "http://127.8.8.8/",
        "https://localhost/mcp",
        "http://LOCALHOST:3845/mcp",
        "http://[::1]:3845/mcp",
        "https://tools.example.com/mcp",
        "HTTPS://Tools.Example.com:443/mcp",
        "http://10.0.0.5:8080/mcp",
    ] {
        assert!(allowed(url, &list).is_ok(), "{url}");
    }
    for url in [
        "http://tools.example.com/mcp",
        "https://tools.example.com/mcp/",
        "https://tools.example.com:8443/mcp",
        "https://tools.example.com/other",
        "http://10.0.0.5/mcp",
        "https://spaced.example.com/mcp",
        "https://query.example.com/mcp",
        "http://localhost.example.com/mcp",
        "http://app.localhost/mcp",
        "http://0.0.0.0:3845/mcp",
        "http://169.254.169.254/",
    ] {
        assert_eq!(allowed(url, &list), Err(Error::Forbidden), "{url}");
    }
    let long = format!("http://localhost/{}", "a".repeat(1024));
    for url in [
        "",
        "localhost:3845/mcp",
        "/mcp",
        "stdio://figma",
        "ftp://localhost/mcp",
        "file:///etc/hosts",
        "http:localhost/mcp",
        "http:///localhost/mcp",
        "http:\\\\localhost\\mcp",
        "http://user@localhost/mcp",
        "http://user:pass@localhost/mcp",
        "http://@localhost/mcp",
        "http://localhost/mcp?a=1",
        "http://localhost/mcp?",
        "http://localhost/mcp#a",
        "http://localhost/mcp#",
        "http://localhost:0/mcp",
        "http://localhost/m cp",
        " http://localhost/mcp",
        "http://local\nhost/mcp",
        "https://query.example.com/mcp?a=1",
        long.as_str(),
    ] {
        assert_eq!(allowed(url, &list), Err(Error::Invalid), "{url}");
    }
}

#[test]
fn events_are_read_across_any_chunks_and_line_ends() {
    let text = "\u{feff}: note\n\nid: 1\ndata:\n\nevent: other\ndata: skipped\n\n\
                event: message\ndata: a\ndata:b\n\ndata:  c\nretry: 5\n\ndata: unfinished\n";
    for end in ["\n", "\r\n", "\r"] {
        let raw = text.replace('\n', end);
        for size in [1, 2, 7, raw.len()] {
            let mut events = Events::default();
            let mut found = Vec::new();
            for mut chunk in raw.as_bytes().chunks(size) {
                while let Some(data) = events.next(&mut chunk).expect("within bounds") {
                    found.push(String::from_utf8(data).expect("text"));
                }
            }
            assert_eq!(found, ["a\nb", " c"], "{end:?} in chunks of {size}");
        }
    }
}

#[test]
fn an_event_grown_over_many_lines_is_bounded() {
    let line = format!("data: {}\n", "x".repeat(MAX_MESSAGE / 4));
    let mut events = Events::default();
    let bounded = (0..5).try_for_each(|_| events.next(&mut line.as_bytes()).map(|_| ()));
    assert_eq!(bounded, Err(Error::Unavailable));
}
