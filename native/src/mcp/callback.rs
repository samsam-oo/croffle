//! Where the browser comes back to after a sign-in: one address on
//! `127.0.0.1`, on a port of the system's choice.
//!
//! Every program and web page on this device can send requests here, so
//! nothing leaves this module except the query of one `GET` that names this
//! exact address and carries the `state` of the sign-in. Anything else is
//! answered here and changes nothing.

use std::io;
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;
use tokio::time::{sleep, timeout};
use url::form_urlencoded;
use zeroize::Zeroizing;

/// External browser callback, also used by the engine's OAuth redirect.
pub(super) const PATH: &str = "/api/mcp/oauth/callback";

/// Largest request without a body. The browser adds the cookies of every
/// other server on `127.0.0.1`.
const MAX_HEAD_BYTES: usize = 32 * 1024;
/// Longest query. As JSON it fits the engine's limit of 4 KiB.
const MAX_QUERY_BYTES: usize = 3 * 1024;
/// Most connections held at once. Browsers open some that they never use.
const MAX_CONNECTIONS: usize = 8;
/// Upper bound for reading one request and refusing it.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// How long the closing page can be fetched.
const PAGE_TIMEOUT: Duration = Duration::from_secs(10);
/// Pause before the listener is used or opened again after it failed.
const RETRY_PAUSE: Duration = Duration::from_millis(200);

const BAD_REQUEST: &str = "400 Bad Request";
const NOT_FOUND: &str = "404 Not Found";
const METHOD_NOT_ALLOWED: &str = "405 Method Not Allowed";
const URI_TOO_LONG: &str = "414 URI Too Long";
const HEAD_TOO_LARGE: &str = "431 Request Header Fields Too Large";

/// A page the browser ends on, at an address without `code` or `state`.
struct Page {
    path: &'static str,
    html: &'static str,
}

const CONNECTED: Page = Page {
    path: "/connected",
    html: "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width\"><title>Croffle</title></head>\
<body><p>The MCP server is connected. You can close this page and return to Croffle.</p>\
</body></html>",
};
const FAILED: Page = Page {
    path: "/failed",
    html: "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width\"><title>Croffle</title></head>\
<body><p>Sign-in did not finish. Close this page and try again in Croffle.</p>\
</body></html>",
};

/// The listener of one sign-in. Dropping it closes the port.
pub(super) struct Callback {
    listener: TcpListener,
    port: u16,
    /// The only `Host` that requests may name, so that no web page reaches
    /// this under a host name of its own.
    host: Arc<str>,
}

impl Callback {
    pub(super) async fn bind() -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let port = listener.local_addr()?.port();
        Ok(Self {
            listener,
            port,
            host: format!("127.0.0.1:{port}").into(),
        })
    }

    pub(super) fn port(&self) -> u16 {
        self.port
    }

    /// The address that the authorization server sends the browser to.
    pub(super) fn redirect_uri(&self) -> String {
        format!("http://{}{PATH}", self.host)
    }

    /// Waits for the browser to come back with `state`. Returns the raw
    /// query and the connection, which [`Self::finish`] answers.
    pub(super) async fn receive(
        &mut self,
        state: Zeroizing<String>,
    ) -> (TcpStream, Zeroizing<String>) {
        let host = Arc::clone(&self.host);
        let state = Arc::new(state);
        self.first(move |stream| {
            let (host, state) = (Arc::clone(&host), Arc::clone(&state));
            answer(stream, move |head| {
                let query = query(target(head, &host)?, &state)?;
                Ok(Zeroizing::new(query.to_owned()))
            })
        })
        .await
    }

    /// Sends the browser on to the page that says how the sign-in ended, and
    /// serves that page once.
    pub(super) async fn finish(mut self, mut browser: TcpStream, connected: bool) {
        let page = if connected { &CONNECTED } else { &FAILED };
        let host = Arc::clone(&self.host);
        let _ = timeout(PAGE_TIMEOUT, async {
            respond(&mut browser, "303 See Other", Some(page.path), "").await;
            drop(browser);
            let served = self.first(move |stream| {
                let host = Arc::clone(&host);
                answer(stream, move |head| {
                    (target(head, &host)? == page.path)
                        .then_some(())
                        .ok_or(NOT_FOUND)
                })
            });
            let (mut stream, ()) = served.await;
            respond(&mut stream, "200 OK", None, page.html).await;
        })
        .await;
    }

    /// Runs `handle` for every connection until one has a result, and drops
    /// the other connections then.
    async fn first<T, F>(&mut self, handle: impl Fn(TcpStream) -> F) -> T
    where
        T: Send + 'static,
        F: Future<Output = Option<T>> + Send + 'static,
    {
        let mut connections = JoinSet::new();
        loop {
            tokio::select! {
                accepted = self.listener.accept(), if connections.len() < MAX_CONNECTIONS => {
                    match accepted {
                        Ok((stream, _)) => {
                            connections.spawn(handle(stream));
                        }
                        // iOS can take the listener away while the app is
                        // suspended. The browser knows only this port, which
                        // cannot be opened again while the listener works.
                        Err(_) => {
                            sleep(RETRY_PAUSE).await;
                            let address = (Ipv4Addr::LOCALHOST, self.port);
                            if let Ok(listener) = TcpListener::bind(address).await {
                                self.listener = listener;
                            }
                        }
                    }
                }
                Some(handled) = connections.join_next() => {
                    if let Ok(Some(result)) = handled {
                        return result;
                    }
                }
            }
        }
    }
}

/// Reads the request on `stream`. Returns what `accept` makes of its head
/// together with the connection, still unanswered; refuses the request with
/// the status that `accept` fails with.
async fn answer<T>(
    mut stream: TcpStream,
    accept: impl FnOnce(&[u8]) -> Result<T, &'static str>,
) -> Option<(TcpStream, T)> {
    timeout(REQUEST_TIMEOUT, async {
        // Never grown, so no copy of a code is left in memory.
        let mut buffer = Zeroizing::new(vec![0_u8; MAX_HEAD_BYTES]);
        let accepted = match read_head(&mut stream, &mut buffer).await {
            Ok(head) => accept(head),
            Err(status) => Err(status),
        };
        match accepted {
            Ok(accepted) => Some((stream, accepted)),
            Err(status) => {
                respond(&mut stream, status, None, "").await;
                None
            }
        }
    })
    .await
    .ok()
    .flatten()
}

/// The request up to the empty line, which must be all there is.
async fn read_head<'a>(
    stream: &mut TcpStream,
    buffer: &'a mut [u8],
) -> Result<&'a [u8], &'static str> {
    const END: &[u8] = b"\r\n\r\n";
    let mut length = 0;
    loop {
        // Reading into no space would wait for more to arrive.
        if length == buffer.len() {
            return Err(HEAD_TOO_LARGE);
        }
        let read = match stream.read(&mut buffer[length..]).await {
            Ok(0) | Err(_) => return Err(BAD_REQUEST),
            Ok(read) => read,
        };
        // The end can arrive in pieces.
        let from = length.saturating_sub(END.len() - 1);
        length += read;
        let end = buffer[from..length]
            .windows(END.len())
            .position(|bytes| bytes == END);
        if let Some(end) = end {
            let head = from + end;
            return if head + END.len() == length {
                Ok(&buffer[..head])
            } else {
                Err(BAD_REQUEST)
            };
        }
    }
}

/// The target of a well-formed `GET` without a body, sent to exactly `host`.
fn target<'a>(head: &'a [u8], host: &str) -> Result<&'a str, &'static str> {
    let mut lines = head
        .split(|&byte| byte == b'\n')
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line));
    let mut request = lines.next().unwrap_or_default().split(|&byte| byte == b' ');
    let (Some(method), Some(target), Some(b"HTTP/1.1"), None) = (
        request.next(),
        request.next(),
        request.next(),
        request.next(),
    ) else {
        return Err(BAD_REQUEST);
    };
    let mut hosts = 0;
    for line in lines {
        let colon = line
            .iter()
            .position(|&byte| byte == b':')
            .ok_or(BAD_REQUEST)?;
        let (name, value) = (&line[..colon], line[colon + 1..].trim_ascii());
        // Also refuses a value continued on the next line.
        if name.is_empty() || !name.iter().all(u8::is_ascii_graphic) || value.contains(&b'\r') {
            return Err(BAD_REQUEST);
        }
        if name.eq_ignore_ascii_case(b"host") {
            hosts += 1;
            if value != host.as_bytes() {
                return Err(BAD_REQUEST);
            }
        } else if name.eq_ignore_ascii_case(b"transfer-encoding")
            || (name.eq_ignore_ascii_case(b"content-length") && value != b"0")
        {
            return Err(BAD_REQUEST);
        }
    }
    if hosts != 1 {
        return Err(BAD_REQUEST);
    }
    if method != b"GET" {
        return Err(METHOD_NOT_ALLOWED);
    }
    std::str::from_utf8(target)
        .ok()
        .filter(|target| target.bytes().all(|byte| byte.is_ascii_graphic()))
        .ok_or(BAD_REQUEST)
}

/// The query of a redirect for `state`, by the rules of the engine's own
/// callback: `state`, `code`, `error`, and `iss` at most once each, and
/// either `code` or `error`.
fn query<'a>(target: &'a str, state: &str) -> Result<&'a str, &'static str> {
    let query = match target.split_once('?') {
        Some((PATH, query)) => query,
        None if target == PATH => return Err(BAD_REQUEST),
        _ => return Err(NOT_FOUND),
    };
    if query.len() > MAX_QUERY_BYTES {
        return Err(URI_TOO_LONG);
    }
    let (mut states, mut codes, mut errors, mut issuers) = (0, 0, 0, 0);
    for (name, value) in form_urlencoded::parse(query.as_bytes()) {
        match &*name {
            "state" if *value == *state => states += 1,
            "state" => return Err(BAD_REQUEST),
            "code" => codes += 1,
            "error" => errors += 1,
            "iss" => issuers += 1,
            _ => {}
        }
    }
    if states == 1 && codes + errors == 1 && issuers <= 1 {
        Ok(query)
    } else {
        Err(BAD_REQUEST)
    }
}

/// Answers and closes the connection. Fails silently: the browser may have
/// gone.
async fn respond(stream: &mut TcpStream, status: &str, location: Option<&str>, html: &str) {
    let location = location
        .map(|path| format!("Location: {path}\r\n"))
        .unwrap_or_default();
    let response = format!(
        "HTTP/1.1 {status}\r\n\
         {location}\
         Content-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store\r\n\
         Referrer-Policy: no-referrer\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Content-Security-Policy: default-src 'none'; base-uri 'none'; \
         form-action 'none'; frame-ancestors 'none'\r\n\
         Connection: close\r\n\r\n{html}",
        html.len()
    );
    if stream.write_all(response.as_bytes()).await.is_ok() {
        let _ = stream.shutdown().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOST: &str = "127.0.0.1:50000";

    #[test]
    fn only_a_plain_get_to_the_exact_host_has_a_target() {
        let cookies: &[u8] = b"GET /x?y HTTP/1.1\r\nhOsT: 127.0.0.1:50000 \r\nCookie: a=\xe9";
        assert_eq!(target(cookies, HOST), Ok("/x?y"));
        for (head, status) in [
            ("", BAD_REQUEST),
            ("GET /x", BAD_REQUEST),
            ("GET /x HTTP/1.0\r\nHost: 127.0.0.1:50000", BAD_REQUEST),
            ("GET  /x HTTP/1.1\r\nHost: 127.0.0.1:50000", BAD_REQUEST),
            ("GET /x y HTTP/1.1\r\nHost: 127.0.0.1:50000", BAD_REQUEST),
            ("GET /\t HTTP/1.1\r\nHost: 127.0.0.1:50000", BAD_REQUEST),
            ("GET /\u{e9} HTTP/1.1\r\nHost: 127.0.0.1:50000", BAD_REQUEST),
            ("GET /x HTTP/1.1", BAD_REQUEST),
            ("GET /x HTTP/1.1\r\nHost: 127.0.0.1", BAD_REQUEST),
            ("GET /x HTTP/1.1\r\nHost: 127.0.0.1:50001", BAD_REQUEST),
            ("GET /x HTTP/1.1\r\nHost: localhost:50000", BAD_REQUEST),
            (
                "GET /x HTTP/1.1\r\nHost: evil.example.com:50000",
                BAD_REQUEST,
            ),
            (
                "GET /x HTTP/1.1\r\nHost: 127.0.0.1:50000\r\nHost: 127.0.0.1:50000",
                BAD_REQUEST,
            ),
            ("GET /x HTTP/1.1\r\nHost : 127.0.0.1:50000", BAD_REQUEST),
            (
                "GET /x HTTP/1.1\r\nHost: 127.0.0.1:50000\r\n folded: x",
                BAD_REQUEST,
            ),
            (
                "GET /x HTTP/1.1\r\nHost: 127.0.0.1:50000\r\nno colon",
                BAD_REQUEST,
            ),
            (
                "GET /x HTTP/1.1\r\nHost: 127.0.0.1:50000\r\nContent-Length: 1",
                BAD_REQUEST,
            ),
            (
                "GET /x HTTP/1.1\r\nHost: 127.0.0.1:50000\r\nTransfer-Encoding: chunked",
                BAD_REQUEST,
            ),
            (
                "HEAD /x HTTP/1.1\r\nHost: 127.0.0.1:50000",
                METHOD_NOT_ALLOWED,
            ),
            (
                "OPTIONS /x HTTP/1.1\r\nHost: 127.0.0.1:50000",
                METHOD_NOT_ALLOWED,
            ),
        ] {
            assert_eq!(target(head.as_bytes(), HOST), Err(status), "{head:?}");
        }
    }

    #[test]
    fn a_query_needs_its_state_and_one_answer() {
        for good in [
            "state=s1&code=c",
            "code=c%2F1&iss=https%3A%2F%2Fauth.example.com&state=s1&session_state=x",
            "error=access_denied&error_description=no&state=s1",
        ] {
            assert_eq!(query(&format!("{PATH}?{good}"), "s1"), Ok(good), "{good}");
        }
        for bad in [
            "",
            "code=c",
            "state=s1",
            "state=s2&code=c",
            "state=&code=c",
            "state=s1&state=s1&code=c",
            "state=s1&state=s2&code=c",
            "state=s1&code=c&code=c",
            "state=s1&code=c&error=x",
            "state=s1&code=c&iss=a&iss=b",
        ] {
            let target = format!("{PATH}?{bad}");
            assert_eq!(query(&target, "s1"), Err(BAD_REQUEST), "{bad}");
        }
        assert_eq!(query(PATH, "s1"), Err(BAD_REQUEST));
        for elsewhere in [
            "/?state=s1&code=c",
            "/connected",
            "/api/mcp/oauth/callback/?state=s1&code=c",
            "//api/mcp/oauth/callback?state=s1&code=c",
            "http://127.0.0.1:50000/api/mcp/oauth/callback?state=s1&code=c",
        ] {
            assert_eq!(query(elsewhere, "s1"), Err(NOT_FOUND), "{elsewhere}");
        }
        let long = format!("{PATH}?state=s1&code={}", "c".repeat(MAX_QUERY_BYTES));
        assert_eq!(query(&long, "s1"), Err(URI_TOO_LONG));
    }
}
