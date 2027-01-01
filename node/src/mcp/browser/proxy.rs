//! The proxy of one bot's browser.
//!
//! A Chrome gets the proxy its bot has when it starts, and keeps it until it
//! ends: [`Gate`] answers the same arguments for every command meanwhile, as
//! another set would make agent-browser restart the browser. All of it fails
//! closed. Nothing ever goes out directly because the proxy does not answer.
//!
//! Three things in Chrome go around a proxy, so a Chrome with one has more
//! than `--proxy-server`:
//!
//! - Loopback and link-local addresses never go to a proxy, and then
//!   [`super::BLOCKED`] refuses them. Chrome does not count the unspecified
//!   address among them, which would be the proxy's own machine, so
//!   [`BYPASS`] does.
//! - Whatever else tries a direct connection finds no address: only the
//!   proxy's name leads anywhere. It is looked up once, here, so that it
//!   cannot lead to this computer's own ports either.
//! - WebRTC sends UDP past every proxy. No argument of Chrome stops it, only
//!   the preference that [`shield`] sets.
//!
//! agent-browser can sign in to a proxy but must not: it gives the proxy's
//! password to every site that asks for one (0.45.0 does not look at the
//! source of `Fetch.authRequired`). Chrome itself takes no credentials for a
//! proxy. So for a proxy with a sign-in, Chrome uses a [`Relay`] on loopback
//! that adds it. Neither of them ever sees the password. Other bots' pages
//! cannot open loopback addresses; other programs on this computer can use
//! the relay, as they can Chrome's own debugger port.

use std::convert::Infallible;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rustls::pki_types::ServerName;
use serde_json::{Map, Value};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, copy_bidirectional};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::{sleep, timeout};
use tokio_rustls::TlsConnector;
use zeroize::Zeroizing;

use super::{BLOCKED, Browser, UNAVAILABLE, private_dir, running, session, web_url};

const BAD_PROXY: &str = "the proxy of this browser is not valid";
const OWN_PROXY: &str = "the proxy of this browser leads to the computer the browser runs on, so \
                         it was not used";
pub(super) const PROXY_DOWN: &str = "the proxy of this browser could not be reached or did not \
                                     reach the site; nothing was opened without it";
/// What Chrome says is the same for a site, for a proxy, and for a [`Relay`]
/// whose proxy does not answer.
pub(super) const NO_LOGIN: &str = "the page was not opened: the site or the proxy of this \
                                   browser wants a sign-in that is missing or wrong, or that \
                                   proxy cannot be reached";

/// Addresses that Chrome would hand to the proxy, which is then the computer
/// they lead to.
const BYPASS: &str = "0.0.0.0;[::];[::ffff:0:0]";
/// The name of a [`Relay`] in Chrome's arguments. It exists nowhere else.
const RELAY: &str = "croffle-proxy.invalid";
/// Where Chrome keeps the WebRTC preference, and the value that leaves only
/// what goes through the proxy.
const PREFERENCES: &str = "Default/Preferences";
const PROXIED_ONLY: &str = "disable_non_proxied_udp";
/// Time for the proxy to take a connection, its handshake included.
const CONNECT: Duration = Duration::from_secs(10);
/// Largest head of one request to the proxy.
const MAX_HEAD: usize = 256 * 1024;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Scheme {
    Http,
    Https,
    Socks5,
}

impl Scheme {
    fn name(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Https => "https",
            Self::Socks5 => "socks5",
        }
    }
}

/// A validated proxy. `login` is the value of `Proxy-Authorization`.
pub(super) struct Proxy {
    scheme: Scheme,
    /// As in a URL, so an IPv6 address is in brackets.
    host: String,
    port: u16,
    login: Option<Zeroizing<String>>,
}

impl Proxy {
    /// Validates what the engine sent, independently of it: it goes into
    /// Chrome's arguments.
    pub(super) fn parse(value: &Value) -> Result<Self, &'static str> {
        let fields = value.as_object().ok_or(BAD_PROXY)?;
        if fields
            .keys()
            .any(|key| !["server", "username", "password"].contains(&key.as_str()))
        {
            return Err(BAD_PROXY);
        }
        let text = |name: &str| match fields.get(name) {
            None => Ok(None),
            Some(Value::String(text)) if !text.is_empty() && !text.contains(char::is_control) => {
                Ok(Some(text.as_str()))
            }
            Some(_) => Err(BAD_PROXY),
        };
        let (scheme, place) = text("server")?
            .and_then(|server| server.split_once("://"))
            .ok_or(BAD_PROXY)?;
        let scheme = match scheme {
            "http" => Scheme::Http,
            "https" => Scheme::Https,
            "socks5" => Scheme::Socks5,
            _ => return Err(BAD_PROXY),
        };
        let (host, port) = place.rsplit_once(':').ok_or(BAD_PROXY)?;
        let port = port.parse().ok().filter(|port| *port != 0);
        let port = port.ok_or(BAD_PROXY)?;
        // The same hosts as for a page, and only as Chrome would write them.
        let url = web_url(&format!("http://{host}/")).map_err(|_| BAD_PROXY)?;
        let plain = |b: u8| b.is_ascii_alphanumeric() || b"._-[]:".contains(&b);
        if url.host_str() != Some(host) || !host.bytes().all(plain) {
            return Err(BAD_PROXY);
        }
        let login = match (text("username")?, text("password")?) {
            (None, None) => None,
            (Some(name), password) if scheme != Scheme::Socks5 && !name.contains(':') => {
                let plain = Zeroizing::new(format!("{name}:{}", password.unwrap_or_default()));
                let code = Zeroizing::new(STANDARD.encode(plain.as_bytes()));
                Some(Zeroizing::new(format!("Basic {}", code.as_str())))
            }
            _ => return Err(BAD_PROXY),
        };
        Ok(Self {
            scheme,
            host: host.to_owned(),
            port,
            login,
        })
    }

    /// The host without the brackets of an IPv6 address.
    fn name(&self) -> &str {
        self.host.trim_matches(['[', ']'])
    }

    /// The address every connection to the proxy uses while one Chrome runs.
    async fn locate(&self) -> Result<SocketAddr, &'static str> {
        let found = timeout(CONNECT, tokio::net::lookup_host((self.name(), self.port)));
        let mut found = match found.await {
            Ok(Ok(found)) => found.peekable(),
            _ => return Err(PROXY_DOWN),
        };
        found.peek().ok_or(PROXY_DOWN)?;
        found.find(|at| !own(at.ip())).ok_or(OWN_PROXY)
    }

    /// Opens a connection to the proxy at `at`, encrypted for `https`.
    async fn connect(&self, at: SocketAddr) -> io::Result<Box<dyn Stream>> {
        let tcp = TcpStream::connect(at).await?;
        tcp.set_nodelay(true)?;
        if self.scheme != Scheme::Https {
            return Ok(Box::new(tcp));
        }
        let config = crate::client::tls_config().map_err(io::Error::other)?;
        let name = ServerName::try_from(self.name().to_owned()).map_err(io::Error::other)?;
        Ok(Box::new(
            TlsConnector::from(config).connect(name, tcp).await?,
        ))
    }
}

trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}

/// Whether `ip` is an address that [`super::BLOCKED`] keeps from pages.
fn own(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => ip.is_loopback() || ip.is_link_local() || ip.is_unspecified(),
        IpAddr::V6(ip) => ip.is_loopback() || ip.is_unicast_link_local() || ip.is_unspecified(),
    }
}

/// What one Chrome was started with.
struct Route {
    arguments: String,
    /// Serves as long as this Chrome.
    _relay: Option<Relay>,
}

impl Route {
    async fn open(proxy: Option<Arc<Proxy>>) -> Result<Self, &'static str> {
        let Some(proxy) = proxy else {
            return Ok(Self {
                arguments: format!("--host-resolver-rules={BLOCKED}"),
                _relay: None,
            });
        };
        let at = proxy.locate().await?;
        let Proxy {
            scheme, host, port, ..
        } = &*proxy;
        if proxy.login.is_none() {
            return Ok(Self {
                arguments: through(scheme.name(), host, proxy.name(), *port, at),
                _relay: None,
            });
        }
        let relay = Relay::start(proxy, at).await.map_err(|_| UNAVAILABLE)?;
        Ok(Self {
            arguments: through("http", RELAY, RELAY, relay.at.port(), relay.at),
            _relay: Some(relay),
        })
    }
}

/// Chrome's arguments for the proxy `host`, called `name` where it is looked
/// up, which is at `at`. Chrome takes the first rule that fits.
fn through(scheme: &str, host: &str, name: &str, port: u16, at: SocketAddr) -> String {
    let ip = match at.ip() {
        IpAddr::V4(ip) => ip.to_string(),
        IpAddr::V6(ip) => format!("[{ip}]"),
    };
    format!(
        "--host-resolver-rules=MAP {name} {ip},MAP * ~NOTFOUND\n\
         --proxy-bypass-list={BYPASS}\n\
         --proxy-server={scheme}://{host}:{port}"
    )
}

/// The proxy of one bot's browser.
#[derive(Default)]
pub(super) struct Gate {
    /// The one the engine named last, for the next Chrome.
    wanted: Mutex<Option<Arc<Proxy>>>,
    /// The latest Chrome's.
    route: tokio::sync::Mutex<Option<Route>>,
}

impl Gate {
    pub(super) fn want(&self, proxy: Option<Proxy>) {
        *self.wanted() = proxy.map(Arc::new);
    }

    fn wanted(&self) -> MutexGuard<'_, Option<Arc<Proxy>>> {
        self.wanted.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The arguments about the network for the Chrome of `bot` on `profile`,
    /// whether it runs or is about to start.
    pub(super) async fn arguments(
        &self,
        browser: &Browser,
        bot: i64,
        profile: &Path,
    ) -> Result<String, &'static str> {
        let mut route = self.route.lock().await;
        let runs = running(profile);
        if let Some(route) = route.as_ref().filter(|_| runs) {
            return Ok(route.arguments.clone());
        }
        let wanted = self.wanted().clone();
        if runs && wanted.is_some() {
            // Left by a node that was killed. It would write its preferences
            // over the ones set here.
            quit(browser, bot, profile).await;
        }
        if wanted.is_some() || !runs {
            shield(profile, wanted.is_some()).map_err(|_| UNAVAILABLE)?;
        }
        let next = Route::open(wanted).await?;
        Ok(route.insert(next).arguments.clone())
    }
}

/// Closes the Chrome on `profile` and waits for its end. The caller limits
/// the time.
async fn quit(browser: &Browser, bot: i64, profile: &Path) {
    let status = browser
        .command()
        .args(["close", "--json"])
        .env("AGENT_BROWSER_SESSION", session(bot))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status();
    let _closed = status.await;
    while running(profile) {
        sleep(Duration::from_millis(50)).await;
    }
}

/// Keeps WebRTC from going around a proxy, or lets it connect again without
/// one. For a `profile` that no Chrome uses. Chrome starts over by itself when
/// it cannot read its preferences.
fn shield(profile: &Path, proxied: bool) -> io::Result<()> {
    let path = profile.join(PREFERENCES);
    let mut all: Map<String, Value> = match std::fs::read(&path) {
        Ok(text) => serde_json::from_slice(&text).unwrap_or_default(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Map::new(),
        Err(error) => return Err(error),
    };
    let set = all
        .get("webrtc")
        .is_some_and(|webrtc| webrtc["ip_handling_policy"] == PROXIED_ONLY);
    if set == proxied {
        return Ok(());
    }
    if proxied {
        let webrtc = all.entry("webrtc").or_insert(Value::Null);
        if !webrtc.is_object() {
            *webrtc = Value::Object(Map::new());
        }
        webrtc["ip_handling_policy"] = PROXIED_ONLY.into();
    } else if let Some(Value::Object(webrtc)) = all.get_mut("webrtc") {
        webrtc.remove("ip_handling_policy");
    }
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    private_dir(dir)?;
    let next = dir.join("Preferences.croffle");
    std::fs::write(&next, serde_json::to_vec(&all)?)?;
    std::fs::rename(next, path)
}

/// Passes the requests of one Chrome on to its proxy with the sign-in added.
struct Relay {
    at: SocketAddr,
    task: JoinHandle<()>,
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Relay {
    async fn start(proxy: Arc<Proxy>, upstream: SocketAddr) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let at = listener.local_addr()?;
        let task = tokio::spawn(async move {
            let mut open = JoinSet::new();
            loop {
                tokio::select! {
                    Some(_) = open.join_next() => {}
                    accepted = listener.accept() => match accepted {
                        Ok((chrome, _)) => {
                            open.spawn(carry(chrome, proxy.clone(), upstream));
                        }
                        // Out of file descriptors, for example.
                        Err(_) => sleep(Duration::from_millis(100)).await,
                    },
                }
            }
        });
        Ok(Self { at, task })
    }
}

/// Carries one connection of Chrome: a tunnel, or a single request for an
/// `http` page. Nothing can be told when it breaks.
async fn carry(mut chrome: TcpStream, proxy: Arc<Proxy>, at: SocketAddr) -> io::Result<()> {
    let Some((request, end)) = head(&mut chrome).await? else {
        return Ok(());
    };
    let Ok(Ok(mut proxied)) = timeout(CONNECT, proxy.connect(at)).await else {
        // Chrome takes this for a proxy it cannot use and says so, where the
        // page would just be empty after a 502.
        let refused = b"HTTP/1.1 407 Proxy Authentication Required\r\n\
            Proxy-Authenticate: Basic realm=\"proxy\"\r\n\
            Content-Length: 0\r\nConnection: close\r\n\r\n";
        chrome.write_all(refused).await?;
        return chrome.shutdown().await;
    };
    // Another request on the same connection would go without the sign-in, so
    // both sides are told to end it after one.
    let tunnel = request.starts_with(b"CONNECT ");
    let login = proxy.login.as_deref().map_or("", String::as_str);
    let signed = with(&request[..end], !tunnel, login);
    proxied.write_all(&signed).await?;
    proxied.write_all(&request[end..]).await?;
    proxied.flush().await?;
    if !tunnel {
        let (mut from_chrome, mut to_chrome) = chrome.split();
        let (mut from_proxy, mut to_proxy) = tokio::io::split(proxied);
        let answer = async {
            if let Some((answer, end)) = head(&mut from_proxy).await? {
                to_chrome.write_all(&with(&answer[..end], true, "")).await?;
                to_chrome.write_all(&answer[end..]).await?;
                tokio::io::copy(&mut from_proxy, &mut to_chrome).await?;
            }
            to_chrome.shutdown().await
        };
        let body = async {
            tokio::io::copy(&mut from_chrome, &mut to_proxy).await?;
            // Chrome is done with it, whatever the proxy still has to say.
            Err::<Infallible, _>(io::Error::from(io::ErrorKind::BrokenPipe))
        };
        return tokio::select! {
            done = answer => done,
            Err(gone) = body => Err(gone),
        };
    }
    copy_bidirectional(&mut chrome, &mut proxied).await?;
    Ok(())
}

/// Reads at least the head of a message, and where its last line ends.
/// `None` when the other side ends before or never ends it.
async fn head(from: &mut (impl AsyncRead + Unpin)) -> io::Result<Option<(Vec<u8>, usize)>> {
    let mut text = Vec::with_capacity(4 * 1024);
    loop {
        let before = text.len().saturating_sub(3);
        if from.read_buf(&mut text).await? == 0 || text.len() > MAX_HEAD {
            return Ok(None);
        }
        if let Some(end) = text[before..].windows(4).position(|at| at == b"\r\n\r\n") {
            return Ok(Some((text, before + end + 2)));
        }
    }
}

/// The `head` of a message, up to its last line, with `login` unless that is
/// empty, and if `last` as the last one on its connection.
fn with(head: &[u8], last: bool, login: &str) -> Zeroizing<Vec<u8>> {
    let mut lines = head.split_inclusive(|byte| *byte == b'\n');
    let mut next = Zeroizing::new(Vec::with_capacity(head.len() + login.len() + 64));
    next.extend_from_slice(lines.next().unwrap_or_default());
    for line in lines {
        let name = line.split(|byte| *byte == b':').next().unwrap_or_default();
        let is = |other: &str| name.eq_ignore_ascii_case(other.as_bytes());
        if !(last && (is("connection") || is("proxy-connection") || is("keep-alive"))) {
            next.extend_from_slice(line);
        }
    }
    if !login.is_empty() {
        next.extend_from_slice(b"Proxy-Authorization: ");
        next.extend_from_slice(login.as_bytes());
        next.extend_from_slice(b"\r\n");
    }
    if last {
        next.extend_from_slice(b"Connection: close\r\n");
    }
    next
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn proxy(server: &str) -> Result<Proxy, &'static str> {
        Proxy::parse(&json!({"server": server}))
    }

    #[test]
    fn only_a_plain_address_gets_into_the_arguments() {
        for server in [
            "http://proxy.example.com:8080",
            "https://proxy.example.com:443",
            "socks5://10.0.0.5:1080",
            "http://[2001:db8::1]:80",
        ] {
            let proxy = proxy(server).expect(server);
            let Proxy { host, port, .. } = &proxy;
            assert_eq!(format!("{}://{host}:{port}", proxy.scheme.name()), server);
        }
        for server in [
            "",
            "proxy.example.com:8080",
            "http://proxy.example.com",
            "http://proxy.example.com:0",
            "http://proxy.example.com:99999",
            "http://proxy.example.com:8080/",
            "http://u:p@proxy.example.com:8080",
            "http://PROXY.example.com:8080",
            "socks4://proxy.example.com:1080",
            "direct://proxy.example.com:1",
            "http://a,direct://:1",
            "socks5://a\n--no-sandbox:1",
            "socks5://a,--no-sandbox:1",
            "socks5://a b:1",
            "http://127.0.0.1:8080",
            "http://127.1:8080",
            "http://localhost:8080",
            "http://a.localhost:8080",
            "http://0.0.0.0:8080",
            "http://169.254.169.254:80",
            "http://[::1]:8080",
            "http://[::ffff:127.0.0.1]:8080",
            "socks5://[fe80::1]:1080",
        ] {
            assert!(proxy(server).is_err(), "{server}");
        }
        for (server, username, password) in [
            ("socks5://proxy.example.com:1080", json!("u"), json!("p")),
            ("http://proxy.example.com:8080", json!("u:v"), json!("p")),
            ("http://proxy.example.com:8080", json!(null), json!("p")),
            (
                "http://proxy.example.com:8080",
                json!("u"),
                json!("p\r\nX: y"),
            ),
        ] {
            let value = json!({"server": server, "username": username, "password": password});
            assert!(Proxy::parse(&value).is_err(), "{value}");
        }
    }

    #[tokio::test]
    async fn a_name_of_this_computer_is_no_proxy() {
        // Resolved like a name that somebody points at it.
        let proxy = Proxy {
            scheme: Scheme::Http,
            host: "localhost".into(),
            port: 9222,
            login: None,
        };
        assert_eq!(proxy.locate().await, Err(OWN_PROXY));
    }

    #[test]
    fn webrtc_is_shielded_only_with_a_proxy_and_nothing_else_changes() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let path = dir.path().join(PREFERENCES);
        let read = || -> Value {
            serde_json::from_slice(&std::fs::read(&path).expect("preferences")).expect("JSON")
        };
        shield(dir.path(), false).expect("nothing to do");
        assert!(!path.exists());
        shield(dir.path(), true).expect("new profile");
        let policy = json!({"webrtc": {"ip_handling_policy": PROXIED_ONLY}});
        assert_eq!(read(), policy);

        let own = json!({"webrtc": {"udp_port_range": "1-2"}, "session": {"restore": 5}});
        std::fs::write(&path, own.to_string()).expect("used profile");
        shield(dir.path(), true).expect("shielded");
        let mut both = own.clone();
        both["webrtc"]["ip_handling_policy"] = PROXIED_ONLY.into();
        assert_eq!(read(), both);
        shield(dir.path(), false).expect("open again");
        assert_eq!(read(), own);
    }

    /// Reads the head of one request and its body of `body` bytes.
    async fn request(stream: &mut TcpStream, body: usize) -> String {
        let mut text = Vec::new();
        loop {
            if let Some(end) = text.windows(4).position(|part| part == b"\r\n\r\n")
                && text.len() == end + 4 + body
            {
                return String::from_utf8(text).expect("text");
            }
            assert_ne!(stream.read_buf(&mut text).await.expect("read"), 0);
        }
    }

    #[tokio::test]
    async fn the_relay_signs_every_request_and_nothing_but_the_proxy_gets_it() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("proxy");
        let upstream = listener.local_addr().expect("address");
        let proxy = Proxy::parse(&json!({
            "server": "http://proxy.example.com:8080", "username": "user", "password": "pässword"
        }));
        let relay = Relay::start(Arc::new(proxy.expect("valid")), upstream)
            .await
            .expect("relay");
        let login = format!("Basic {}", STANDARD.encode("user:pässword"));

        let mut chrome = TcpStream::connect(relay.at).await.expect("connect");
        chrome
            .write_all(
                b"POST http://site.example/ HTTP/1.1\r\nHost: site.example\r\n\
                  Proxy-Connection: keep-alive\r\nContent-Length: 4\r\n\r\nbo",
            )
            .await
            .expect("first part");
        let (mut proxied, _) = listener.accept().await.expect("request");
        chrome.write_all(b"dy").await.expect("second part");
        assert_eq!(
            request(&mut proxied, 4).await,
            format!(
                "POST http://site.example/ HTTP/1.1\r\nHost: site.example\r\n\
                 Content-Length: 4\r\nProxy-Authorization: {login}\r\n\
                 Connection: close\r\n\r\nbody"
            )
        );
        // Keeping the connection, it would get a second request unsigned.
        proxied
            .write_all(
                b"HTTP/1.1 200 OK\r\nConnection: keep-alive\r\nContent-Length: 6\r\n\r\nanswer",
            )
            .await
            .expect("answer");
        drop(proxied);
        let mut answer = String::new();
        chrome.read_to_string(&mut answer).await.expect("answer");
        assert_eq!(
            answer,
            "HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nanswer"
        );

        let mut chrome = TcpStream::connect(relay.at).await.expect("connect");
        chrome
            .write_all(b"CONNECT site.example:443 HTTP/1.1\r\nHost: site.example:443\r\n\r\n")
            .await
            .expect("tunnel");
        let (mut proxied, _) = listener.accept().await.expect("request");
        assert!(
            request(&mut proxied, 0)
                .await
                .contains(&format!("\r\nProxy-Authorization: {login}\r\n"))
        );
        // What goes through the tunnel is the site's alone.
        chrome
            .write_all(b"GET / HTTP/1.1\r\n\r\n")
            .await
            .expect("site");
        assert_eq!(request(&mut proxied, 0).await, "GET / HTTP/1.1\r\n\r\n");

        // No proxy, no page. Bound without listening, a socket refuses, and no
        // other test gets its port.
        let unreachable = tokio::net::TcpSocket::new_v4().expect("socket");
        unreachable
            .bind((Ipv4Addr::LOCALHOST, 0).into())
            .expect("bind");
        let proxy = Proxy::parse(&json!({"server": "http://proxy.example.com:8080"}));
        let upstream = unreachable.local_addr().expect("address");
        let relay = Relay::start(Arc::new(proxy.expect("valid")), upstream)
            .await
            .expect("relay");
        let mut chrome = TcpStream::connect(relay.at).await.expect("connect");
        chrome
            .write_all(b"GET http://site.example/ HTTP/1.1\r\n\r\n")
            .await
            .expect("request");
        let mut answer = String::new();
        chrome.read_to_string(&mut answer).await.expect("answer");
        assert!(answer.starts_with("HTTP/1.1 407 "), "{answer}");
    }
}
