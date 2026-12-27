//! The server address chosen in the launcher: reading what was typed,
//! checking that a croffle engine answers there, and remembering the origin
//! in the app's configuration directory.
//!
//! What is typed may be a pairing link. Its token goes only into the address
//! of the page that the window opens next, never into a request made here,
//! the saved file, or an error.
//!
//! Errors are the codes that `connect_server` rejects with. They never carry
//! the address or a system error.

use std::fs::File;
use std::io::Read as _;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use reqwest::header::CONTENT_TYPE;
use reqwest::redirect::Policy;
use reqwest::{Client, Response, StatusCode};
use serde::Deserialize;
use url::{Host, Url};
use zeroize::Zeroizing;

use crate::origin::{EngineOrigin, OriginError};
use crate::shell::{Engine, PAIR, Session, Shell};
use crate::{INVALID, UNAVAILABLE, blocking, file};

/// Plain `http` to a host that is not local.
const INSECURE: &str = "insecure";
/// No usable answer: no connection, an untrusted certificate, a timeout, or
/// a server that is temporarily down.
const UNREACHABLE: &str = "unreachable";
/// Something answers, but not as a croffle engine with its web UI.
const NOT_ENGINE: &str = "not_engine";
/// A croffle engine that this device has no key for, typed without a pairing
/// link.
const PAIRING_REQUIRED: &str = "pairing_required";

/// The file in the configuration directory that holds the origin.
const FILE: &str = "server";
/// More than the longest origin: a scheme, a host name of 253 characters,
/// and a port.
const MAX_FILE_BYTES: u64 = 512;
/// Upper bound for each request of [`probe`], including its body.
const TIMEOUT: Duration = Duration::from_secs(10);
const MAX_HEALTH_BYTES: usize = 1024;

/// What was typed: an engine, and the token if it was a pairing link.
pub(crate) struct Address {
    pub(crate) origin: EngineOrigin,
    token: Option<Zeroizing<String>>,
}

impl Address {
    /// Reads an address that [`parse`] takes, or a whole pairing link:
    /// `http(s)://host[:port]`, an optional `/`, and `#pair=` with 64
    /// hexadecimal digits.
    fn typed(text: &str) -> Result<Self, &'static str> {
        let text = text.trim_matches(' ');
        let Some((page, fragment)) = text.split_once('#') else {
            return Ok(Self {
                origin: parse(text)?,
                token: None,
            });
        };
        let token = fragment
            .strip_prefix(PAIR)
            .filter(|token| token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or(INVALID)?;
        // `parse` would add a scheme and ignore the space.
        if !page.contains("://") || page.ends_with(' ') {
            return Err(INVALID);
        }
        Ok(Self {
            origin: parse(page)?,
            token: Some(Zeroizing::new(token.to_owned())),
        })
    }

    /// Whether this is a pairing link.
    pub(crate) fn pairs(&self) -> bool {
        self.token.is_some()
    }

    /// The page to open: the engine's own, which takes the token of a pairing
    /// link out of its address when it starts.
    pub(crate) fn page(&self) -> Url {
        let mut page = self.origin.url().clone();
        if let Some(token) = &self.token {
            let fragment = Zeroizing::new(format!("{PAIR}{}", token.as_str()));
            page.set_fragment(Some(&fragment));
        }
        page
    }
}

/// Only a whole pairing link may leave the Windows clipboard reader. Return
/// the validated page, not arbitrary clipboard text or different parse errors.
#[cfg(any(windows, test))]
pub(crate) fn pairing_link(text: &str) -> Result<String, &'static str> {
    let address = Address::typed(text).map_err(|_| INVALID)?;
    if !address.pairs() {
        return Err(INVALID);
    }
    Ok(address.page().into())
}

/// Decides whether `attempt` may open the engine typed as `text`: one that
/// answers and that this device has a key for, unless `text` is a pairing
/// link. The engine that the launcher connects to by itself opens without a
/// key too; its page then asks for the launcher again.
pub(crate) async fn admit(
    shell: &Shell,
    attempt: u64,
    text: &str,
) -> Result<Address, &'static str> {
    let address = Address::typed(text)?;
    let needs_key = !address.pairs() && !shell.resumes(&address.origin);
    if let Err(code) = probe(&address.origin).await {
        shell.unreached(attempt);
        return Err(code);
    }
    if needs_key {
        let engine = shell.engine(&address.origin).ok_or(UNAVAILABLE)?;
        if !paired(engine).await? {
            return Err(PAIRING_REQUIRED);
        }
    }
    Ok(address)
}

/// Settles `session`, whose page has started: its engine takes the place of
/// the one used before if it is the saved one already or this device has a
/// key for it. A key that cannot be read counts as none. See
/// [`Shell::settle`].
pub(crate) async fn settle(shell: &Shell, session: &Session) -> bool {
    let replaces =
        shell.is_saved(session) || paired(Arc::clone(session.engine())).await == Ok(true);
    shell.settle(session, replaces)
}

/// Whether this device has a key for `engine`.
async fn paired(engine: Arc<Engine>) -> Result<bool, &'static str> {
    blocking(move || Ok(engine.keys.load()?.map(Zeroizing::new).is_some()))
        .await
        .map_err(|_| UNAVAILABLE)
}

/// The origin meant by a typed address: `host[:port]`, which means `https`,
/// or a whole origin. Stricter than [`EngineOrigin::parse`], because a URL
/// parser drops or rewrites some characters and would then connect to
/// something other than what the user sees.
pub(crate) fn parse(address: &str) -> Result<EngineOrigin, &'static str> {
    let address = address.trim_matches(' ');
    let (scheme, rest) = address.split_once("://").unwrap_or(("https", address));
    if !["https", "http"]
        .iter()
        .any(|known| scheme.eq_ignore_ascii_case(known))
    {
        return Err(INVALID);
    }
    let authority = rest.strip_suffix('/').unwrap_or(rest);
    if !authority
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b".-:[]".contains(&byte))
    {
        return Err(INVALID);
    }
    // The colons of an IPv6 address are inside its brackets.
    let host_end = authority
        .rfind(']')
        .map(|bracket| bracket + 1)
        .or_else(|| authority.find(':'))
        .unwrap_or(authority.len());
    let (host, port) = authority.split_at(host_end);
    let valid_port = port.is_empty()
        || port
            .strip_prefix(':')
            .and_then(|digits| digits.parse::<u16>().ok())
            .is_some_and(|number| number != 0);
    if !valid_port {
        return Err(INVALID);
    }
    let origin =
        EngineOrigin::parse(&format!("{scheme}://{authority}")).map_err(|error| match error {
            OriginError::Insecure => INSECURE,
            _ => INVALID,
        })?;
    // Shorthand, octal, and hexadecimal IPv4 addresses such as `127.1`.
    if let Some(Host::Ipv4(ip)) = origin.url().host()
        && ip.to_string() != host
    {
        return Err(INVALID);
    }
    Ok(origin)
}

/// Checks that a croffle engine with its web UI answers at `origin`. Sends
/// no credentials and follows no redirect, which could lead to an origin the
/// user did not choose. The system decides which certificates are trusted,
/// as it does for the page itself.
async fn probe(origin: &EngineOrigin) -> Result<(), &'static str> {
    let client = Client::builder()
        .redirect(Policy::none())
        .retry(reqwest::retry::never())
        .no_proxy()
        .timeout(TIMEOUT)
        .build()
        .map_err(|_| UNAVAILABLE)?;
    let page = origin.url().clone();
    let mut health = page.clone();
    health.set_path("/healthz");
    // Both at once, so that `TIMEOUT` bounds the whole check.
    let (health, page) = tokio::join!(check_health(&client, health), check_page(&client, page));
    health.and(page)
}

/// `GET /healthz` answers `{"status":"ok"}`.
async fn check_health(client: &Client, url: Url) -> Result<(), &'static str> {
    #[derive(Deserialize)]
    struct Health<'a> {
        status: &'a str,
    }

    let mut response = get(client, url).await?;
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| UNREACHABLE)? {
        if body.len() + chunk.len() > MAX_HEALTH_BYTES {
            return Err(NOT_ENGINE);
        }
        body.extend_from_slice(&chunk);
    }
    match serde_json::from_slice::<Health<'_>>(&body) {
        Ok(Health { status: "ok" }) => Ok(()),
        _ => Err(NOT_ENGINE),
    }
}

/// `GET /` answers with an HTML document. An engine without its web UI does
/// not.
async fn check_page(client: &Client, url: Url) -> Result<(), &'static str> {
    let response = get(client, url).await?;
    let html = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|media_type| media_type.trim().eq_ignore_ascii_case("text/html"));
    if html { Ok(()) } else { Err(NOT_ENGINE) }
}

/// The response to a `GET`, if its status is 200.
async fn get(client: &Client, url: Url) -> Result<Response, &'static str> {
    let response = client.get(url).send().await.map_err(|_| UNREACHABLE)?;
    match response.status() {
        StatusCode::OK => Ok(response),
        // The engine without its database, or a proxy without the engine.
        StatusCode::BAD_GATEWAY | StatusCode::SERVICE_UNAVAILABLE | StatusCode::GATEWAY_TIMEOUT => {
            Err(UNREACHABLE)
        }
        _ => Err(NOT_ENGINE),
    }
}

/// The origin saved in `dir`. A file that is missing, unreadable, or not
/// exactly what [`save`] writes counts as no saved origin.
pub(crate) fn load(dir: &Path) -> Option<EngineOrigin> {
    let mut text = String::new();
    File::open(dir.join(FILE))
        .ok()?
        .take(MAX_FILE_BYTES)
        .read_to_string(&mut text)
        .ok()?;
    parse(&text).ok().filter(|origin| origin.as_str() == text)
}

/// Saves `origin` in `dir`, which is created if missing. On failure the
/// previously saved origin stays.
pub(crate) fn save(dir: &Path, origin: &EngineOrigin) -> Result<(), &'static str> {
    file::replace(dir, FILE, origin.as_str().as_bytes()).map_err(|_| UNAVAILABLE)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::net::{Ipv4Addr, TcpListener, TcpStream};
    use std::thread;

    use tauri::async_runtime::block_on;

    use super::*;
    use crate::shell::{Mode, Pairing};

    const HEALTHY: &str =
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{\"status\":\"ok\"}";
    const PAGE: &str =
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<!doctype html>";

    fn parsed(address: &str) -> Result<String, &'static str> {
        parse(address).map(|origin| origin.as_str().to_owned())
    }

    /// Starts a loopback server that answers `/healthz` with `health` and
    /// `/` with `page`. `/moved/health` and `/moved/page` are what a real
    /// engine would answer, for redirects.
    fn serve(health: &str, page: &str) -> EngineOrigin {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind");
        let address = listener.local_addr().expect("address");
        let (health, page) = (health.to_owned(), page.to_owned());
        thread::spawn(move || {
            for stream in listener.incoming() {
                let (health, page) = (health.clone(), page.clone());
                thread::spawn(move || answer(stream.expect("accept"), &health, &page));
            }
        });
        EngineOrigin::parse(&format!("http://{address}")).expect("origin")
    }

    fn probed(health: &str, page: &str) -> Result<(), &'static str> {
        block_on(probe(&serve(health, page)))
    }

    /// The page that a new attempt at `text` may open.
    fn admitted(shell: &Shell, text: &str) -> Result<String, &'static str> {
        let attempt = shell.attempt().expect("attempt");
        block_on(admit(shell, attempt, text)).map(|address| address.page().into())
    }

    /// Answers one request and closes the connection, which ends the body.
    fn answer(mut stream: TcpStream, health: &str, page: &str) {
        let mut path = None;
        for line in BufReader::new(&stream).lines() {
            let line = line.expect("request");
            if line.is_empty() {
                break;
            }
            path = path.or_else(|| line.split(' ').nth(1).map(str::to_owned));
        }
        let response = match path.as_deref() {
            Some("/healthz") => health,
            Some("/") => page,
            Some("/moved/health") => HEALTHY,
            Some("/moved/page") => PAGE,
            _ => return,
        };
        // The client may hang up first, for example on a body that is too
        // long.
        let _ = stream.write_all(response.as_bytes());
    }

    #[test]
    fn typed_addresses_become_normalized_origins() {
        for (address, expected) in [
            ("engine.example.com", "https://engine.example.com"),
            (" Engine.Example.com/ ", "https://engine.example.com"),
            ("engine.example.com:443", "https://engine.example.com"),
            ("engine.example.com:8443", "https://engine.example.com:8443"),
            ("HTTPS://engine.example.com", "https://engine.example.com"),
            ("localhost:8080", "https://localhost:8080"),
            ("127.0.0.1:8443", "https://127.0.0.1:8443"),
            ("[::1]:8443", "https://[::1]:8443"),
            ("http://127.0.0.1:8080", "http://127.0.0.1:8080"),
            ("http://[0:0:0:0:0:0:0:1]:8080/", "http://[::1]:8080"),
        ] {
            assert_eq!(parsed(address).as_deref(), Ok(expected), "{address:?}");
        }
    }

    #[test]
    fn addresses_that_could_mislead_are_refused() {
        for address in [
            "",
            " ",
            "/",
            "https://",
            "https:engine.example.com",
            "https:/engine.example.com",
            "https:///engine.example.com",
            "//engine.example.com",
            "ftp://engine.example.com",
            "tauri://localhost",
            "javascript:alert(1)",
            "ht\ttps://engine.example.com",
            "engine.example.com//",
            "engine.example.com/app",
            "engine.example.com?x",
            "engine.example.com#x",
            "engine.example.com\\@other.example.com",
            "user@engine.example.com",
            "https://user:secret@engine.example.com",
            "engine.example.com\n",
            "engine\t.example.com",
            "engine .example.com",
            "engine.example.com\0",
            "engine%2eexample.com",
            "\u{ff45}ngine.example.com",
            "engine.example.com.",
            "engine_1.example.com",
            "engine.example.com:",
            "engine.example.com:0",
            "engine.example.com:65536",
            "engine.example.com:80:80",
            "engine.example.com:https",
            "::1",
            "[::1",
            "[::1]8080",
            "http://127.1:8080",
            "http://0x7f.0.0.1",
            "http://2130706433",
            "https://0177.0.0.1",
        ] {
            assert_eq!(parsed(address), Err(INVALID), "{address:?}");
        }
    }

    #[test]
    fn a_pairing_link_opens_only_its_own_engine_with_its_token() {
        let token = "0123456789abcdef".repeat(4);
        for (page, origin) in [
            ("https://engine.example.com/", "https://engine.example.com"),
            ("https://engine.example.com", "https://engine.example.com"),
            (
                "  HTTPS://Engine.example.com:443/",
                "https://engine.example.com",
            ),
            ("http://127.0.0.1:8080/", "http://127.0.0.1:8080"),
            ("http://[::1]:8080", "http://[::1]:8080"),
        ] {
            let address = Address::typed(&format!("{page}#pair={token} ")).expect(page);
            assert!(address.pairs());
            assert_eq!(address.origin.as_str(), origin);
            // Saved and probed, so never with the token.
            assert_eq!(address.origin.url().as_str(), format!("{origin}/"));
            assert_eq!(address.page().as_str(), format!("{origin}/#pair={token}"));
        }
        let bare = Address::typed("engine.example.com").expect("address");
        assert!(!bare.pairs());
        assert_eq!(bare.page().as_str(), "https://engine.example.com/");
    }

    #[test]
    fn paste_only_returns_a_complete_pairing_link() {
        let token = "ab".repeat(32);
        let link = format!("https://engine.example.com/#pair={token}");
        assert_eq!(
            pairing_link(&format!(" HTTPS://Engine.example.com:443#pair={token} ")),
            Ok(link.clone())
        );
        for text in [
            token.clone(),
            "engine.example.com".to_owned(),
            "https://engine.example.com/".to_owned(),
            format!("http://engine.example.com/#pair={token}"),
            format!("{link}\r\nmore text"),
        ] {
            assert_eq!(pairing_link(&text), Err(INVALID));
        }
    }

    #[cfg(windows)]
    #[test]
    fn webview2_hosts_cannot_be_paired_or_restored() {
        let dir = tempfile::tempdir().expect("directory");
        for text in ["https://tauri.localhost", "https://ipc.localhost"] {
            let link = format!("{text}/#pair={}", "ab".repeat(32));
            assert_eq!(Address::typed(&link).err(), Some(INVALID));
            fs::write(dir.path().join(FILE), text).expect("write");
            assert!(load(dir.path()).is_none());
        }
    }

    #[test]
    fn anything_but_a_whole_pairing_link_is_refused() {
        let token = "0123456789abcdef".repeat(4);
        for text in [
            // The token alone is no host name to look up.
            token.clone(),
            "7".repeat(64),
            format!("https://{token}"),
            format!("https://{token}/"),
            format!("#pair={token}"),
            format!("pair={token}"),
            format!("engine.example.com/#pair={token}"),
            format!("https:engine.example.com/#pair={token}"),
            format!("https://#pair={token}"),
            format!("ftp://engine.example.com/#pair={token}"),
            format!("tauri://localhost/#pair={token}"),
            format!("https://user@engine.example.com/#pair={token}"),
            format!("https://user:secret@engine.example.com/#pair={token}"),
            format!("https://engine.example.com/app#pair={token}"),
            format!("https://engine.example.com//#pair={token}"),
            format!("https://engine.example.com/?#pair={token}"),
            format!("https://engine.example.com/?a=b#pair={token}"),
            format!("https://engine.example.com/ #pair={token}"),
            format!("https://engine.example.com/%23pair={token}"),
            format!("https://engine.example.com/##pair={token}"),
            format!("https://engine.example.com/#PAIR={token}"),
            format!("https://engine.example.com/#connect={token}"),
            format!("https://engine.example.com/#{token}"),
            format!("https://engine.example.com/#pair={token}0"),
            format!("https://engine.example.com/#pair={}", &token[1..]),
            format!("https://engine.example.com/#pair={}g", &token[1..]),
            format!("https://engine.example.com/#pair= {}", &token[1..]),
            format!("https://engine.example.com/#pair={token}&a=b"),
            format!("https://engine.example.com/#pair={token}#"),
            format!("https://engine.example.com/#pair={token}\n"),
            "https://engine.example.com/#pair=".to_owned(),
            "https://engine.example.com/#".to_owned(),
        ] {
            assert_eq!(Address::typed(&text).err(), Some(INVALID), "{text:?}");
        }
        let insecure = format!("http://engine.example.com/#pair={token}");
        assert_eq!(Address::typed(&insecure).err(), Some(INSECURE));
    }

    #[test]
    fn a_typed_engine_needs_a_key_or_a_pairing_link() {
        let shell = Shell::launcher(None, None, None);
        let origin = serve(HEALTHY, PAGE);
        let bare = origin.as_str();
        assert_eq!(admitted(&shell, bare), Err(PAIRING_REQUIRED));

        let link = format!("{bare}/#pair={}", "ab".repeat(32));
        assert_eq!(admitted(&shell, &link), Ok(link.clone()));
        // The link was not kept for the next attempt.
        assert_eq!(admitted(&shell, bare), Err(PAIRING_REQUIRED));

        let engine = shell.engine(&origin).expect("engine");
        engine.keys.save(&"c".repeat(64)).expect("save");
        assert_eq!(admitted(&shell, bare), Ok(format!("{bare}/")));
        // The key of one engine says nothing about another.
        let other = serve(HEALTHY, PAGE);
        assert_eq!(admitted(&shell, other.as_str()), Err(PAIRING_REQUIRED));
    }

    #[test]
    fn a_new_engine_replaces_the_saved_one_only_with_a_key() {
        let home = EngineOrigin::parse("https://home.example.com").expect("origin");
        let shell = Shell::launcher(None, Some(home), None);
        let saved = shell.session().expect("saved engine");
        assert!(shell.started(&saved));
        assert!(block_on(settle(&shell, &saved)));
        assert!(shell.leave(&saved, None));

        let open = || {
            let origin = EngineOrigin::parse("https://settle.example.com").expect("origin");
            let attempt = shell.attempt().expect("attempt");
            let session = shell
                .open(attempt, origin, true, |_| true)
                .expect("session");
            assert!(shell.started(&session));
            session
        };
        let unpaired = open();
        assert!(!block_on(settle(&shell, &unpaired)));
        assert!(!block_on(unpaired.settled()));
        assert!(shell.leave(&unpaired, Some(Pairing::Failed)));
        let info = shell.info().expect("launcher");
        assert_eq!(info.saved.as_deref(), Some("https://home.example.com"));

        let paired = open();
        let key = "d".repeat(64);
        paired.engine().keys.save(&key).expect("save");
        assert!(!block_on(settle(&shell, &unpaired)));
        assert!(block_on(settle(&shell, &paired)));
        assert!(!block_on(settle(&shell, &paired)));
        assert!(block_on(paired.settled()));
    }

    #[test]
    fn an_engine_that_does_not_answer_is_not_reported_as_unpaired() {
        let shell = Shell::launcher(None, None, None);
        let other = serve(HEALTHY, HEALTHY);
        let link = format!("{}/#pair={}", other.as_str(), "ab".repeat(32));
        for text in [other.as_str(), &link] {
            assert_eq!(admitted(&shell, text), Err(NOT_ENGINE));
        }
    }

    #[test]
    fn the_engine_of_this_run_opens_without_a_key_until_its_page_asks_for_one() {
        let origin = serve(HEALTHY, PAGE);
        let bare = origin.as_str();
        let shell = Shell::launcher(Some(&origin), None, None);
        // Another address than the one the launcher connects to by itself.
        let other = serve(HEALTHY, PAGE);
        assert_eq!(admitted(&shell, other.as_str()), Err(PAIRING_REQUIRED));

        let attempt = shell.attempt().expect("attempt");
        let address = block_on(admit(&shell, attempt, bare)).expect("resumed");
        let session = shell
            .open(attempt, address.origin, false, |_| true)
            .expect("session");
        assert!(shell.started(&session));
        assert!(shell.leave(&session, Some(Pairing::Required)));
        assert_eq!(shell.info().expect("launcher").mode, Mode::Pair);
        assert_eq!(admitted(&shell, bare), Err(PAIRING_REQUIRED));
    }

    #[test]
    fn plain_http_needs_a_local_host() {
        for address in ["http://engine.example.com", "HTTP://203.0.113.7:8080"] {
            assert_eq!(parsed(address), Err(INSECURE), "{address:?}");
        }
    }

    #[test]
    fn an_engine_with_its_web_ui_passes() {
        assert_eq!(probed(HEALTHY, PAGE), Ok(()));
    }

    #[test]
    fn other_servers_are_not_an_engine() {
        let long = format!(
            "HTTP/1.1 200 OK\r\n\r\n{{\"status\":\"ok\"{}}}",
            " ".repeat(MAX_HEALTH_BYTES)
        );
        for (case, health, page) in [
            ("no health route", "HTTP/1.1 404 Not Found\r\n\r\n", PAGE),
            ("HTML for every path", PAGE, PAGE),
            (
                "another status",
                "HTTP/1.1 200 OK\r\n\r\n{\"status\":\"starting\"}",
                PAGE,
            ),
            ("health too long", long.as_str(), PAGE),
            (
                "health redirects",
                "HTTP/1.1 302 Found\r\nLocation: /moved/health\r\n\r\n",
                PAGE,
            ),
            (
                "page redirects",
                HEALTHY,
                "HTTP/1.1 302 Found\r\nLocation: /moved/page\r\n\r\n",
            ),
            ("no web UI", HEALTHY, "HTTP/1.1 404 Not Found\r\n\r\n"),
            ("page is not HTML", HEALTHY, HEALTHY),
        ] {
            assert_eq!(probed(health, page), Err(NOT_ENGINE), "{case}");
        }
    }

    #[test]
    fn a_server_that_is_down_is_unreachable() {
        let down = "HTTP/1.1 503 Service Unavailable\r\n\r\n{\"status\":\"unavailable\"}";
        assert_eq!(probed(down, PAGE), Err(UNREACHABLE));

        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind");
        let address = listener.local_addr().expect("address");
        drop(listener);
        let origin = EngineOrigin::parse(&format!("http://{address}")).expect("origin");
        assert_eq!(block_on(probe(&origin)), Err(UNREACHABLE));
    }

    #[test]
    fn saving_replaces_the_normalized_origin() {
        let root = tempfile::tempdir().expect("directory");
        let dir = root.path().join("config");
        assert!(load(&dir).is_none());
        for (address, expected) in [
            ("http://LOCALHOST:8080/", "http://localhost:8080"),
            ("Engine.example.com:443", "https://engine.example.com"),
        ] {
            save(&dir, &parse(address).expect("origin")).expect("save");
            let text = fs::read_to_string(dir.join(FILE)).expect("file");
            assert_eq!(text, expected);
            let loaded = load(&dir).expect("saved origin");
            assert_eq!(loaded.as_str(), expected);
        }
        // No temporary file is left behind.
        assert_eq!(fs::read_dir(&dir).expect("directory").count(), 1);
    }

    #[test]
    fn a_failed_save_reports_unavailable() {
        let root = tempfile::tempdir().expect("directory");
        let blocked = root.path().join("file");
        fs::write(&blocked, "").expect("write");
        let origin = parse("engine.example.com").expect("origin");
        assert_eq!(save(&blocked, &origin), Err(UNAVAILABLE));
    }

    #[test]
    fn an_altered_file_is_no_saved_origin() {
        let dir = tempfile::tempdir().expect("directory");
        let padded = format!("https://engine.example.com{}", " ".repeat(600));
        for text in [
            "",
            "engine.example.com",
            "https://engine.example.com/",
            "https://engine.example.com\n",
            "https://ENGINE.example.com",
            "https://engine.example.com:443",
            "https://engine.example.com:0",
            "https://user@engine.example.com",
            "http://engine.example.com",
            "tauri://localhost",
            padded.as_str(),
        ] {
            fs::write(dir.path().join(FILE), text).expect("write");
            assert!(load(dir.path()).is_none(), "{text:?}");
        }
        fs::write(dir.path().join(FILE), b"https://\xff").expect("write");
        assert!(load(dir.path()).is_none());
    }
}
