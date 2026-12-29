//! One consistent desktop identity for the browser image's
//! `CROFFLE_BROWSER_PLATFORM` presets.
//!
//! `deploy/browser/chromium.sh` can only choose the user agent string, which
//! makes Chromium blank its high-entropy client hints and leaves
//! `navigator.platform` as it was. This keeps one more connection to the
//! bot's own Chrome, on its existing loopback endpoint, that gives every
//! page, frame, and worker the matching values before it runs. Brands and
//! version are those of the running Chromium.
//!
//! New targets wait for this connection, so each gets its release right
//! behind the override, whatever becomes of that. Chrome itself releases
//! them when the connection ends. A bot's action never fails because of it.
//!
//! `navigator.platform` needs more. Blink keeps one override per tab, and every
//! debugger session writes its own or none: the last attached one when the
//! tab moves to another process, any one when it detaches. agent-browser
//! attaches to a new tab after this connection and [`super::forms`] comes and
//! goes, so new tabs get a second session behind agent-browser's, and an
//! action's end restores what its connections wiped ([`Acting`]).
//!
//! The connection asks for nothing about the bot's pages. Chrome names the
//! URL of each new target; it is neither kept nor logged. Everything else
//! that sites can observe stays as Chromium has it, except that
//! [`super::CHROME_ARGS`] keeps `navigator.webdriver` false. Two places keep saying Linux because Chromium offers no override:
//! `navigator.platform` in workers, and the `Sec-CH-UA-Platform` header of the
//! first request of a tab that a `noopener` link opens. Only intercepting
//! that request, with whatever a form sends in it, could change the latter.
//! Cloudflare's check refuses a person in a Linux Chromium that says Windows,
//! so `linux`, which contradicts nothing, is the default everywhere.

use std::collections::BTreeSet;
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio::sync::{Notify, oneshot};
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep, sleep_until, timeout_at};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{WebSocketStream, client_async};
use url::Url;

use super::Browser;

const PLATFORM_ENV: &str = "CROFFLE_BROWSER_PLATFORM";
/// Longest an action waits for the identity once its Chrome runs.
const LIMIT: Duration = Duration::from_secs(3);
/// Time without another attempt after a Chrome did not take the connection,
/// so that not every action waits for [`LIMIT`].
const PAUSE: Duration = Duration::from_secs(60);
/// agent-browser attaches at once to a tab it opened, and loads its page only
/// after more exchanges with it.
const EARLY: Duration = Duration::from_millis(50);
/// It attaches to a tab that a page opened within about 100 ms, or when the
/// command it is running ends.
const SETTLED: Duration = Duration::from_millis(500);
/// A page of Chromium's own. `navigator.userAgentData` exists only in secure
/// contexts, which `about:blank` is not. agent-browser ignores such tabs.
const OWN_PAGE: &str = "chrome://version/";
const PAGE_OVERRIDE: &str = "Emulation.setUserAgentOverride";
const BRANDS: &str = "navigator.userAgentData?.brands";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Preset {
    Linux,
    Windows,
    MacOs,
}

impl Preset {
    /// `None` leaves the browser alone. chromium.sh refuses to start with a
    /// value unknown here.
    fn from_env() -> Option<Self> {
        match std::env::var(PLATFORM_ENV).ok()?.as_str() {
            "linux" => Some(Self::Linux),
            "windows" => Some(Self::Windows),
            "macos" => Some(Self::MacOs),
            _ => None,
        }
    }

    /// The parameters of `setUserAgentOverride` for the Chromium that calls
    /// itself `product`, such as `Chrome/1.2.3.4`, and has `brands`.
    fn identity(self, product: &str, brands: &Value) -> Option<Value> {
        let (_, version) = product.split_once('/')?;
        let (major, _) = version.split_once('.')?;
        let brands = brands.as_array().filter(|brands| !brands.is_empty())?;
        let full = brands
            .iter()
            .map(|entry| {
                let short = entry["version"].as_str()?;
                let version = if short == major {
                    version.to_owned()
                } else {
                    // The made-up brand has a version of its own.
                    format!("{short}.0.0.0")
                };
                Some(json!({"brand": entry["brand"].as_str()?, "version": version}))
            })
            .collect::<Option<Vec<_>>>()?;
        // The user agent and `navigator.platform` are frozen in Chromium and
        // name neither the OS version nor the processor. The client hints do:
        // Windows 11 24H2, and a Mac with Apple silicon.
        let (system, navigator, platform, platform_version, architecture) = match self {
            // Chromium leaves the version empty on Linux.
            Self::Linux => ("X11; Linux x86_64", None, "Linux", "", native()),
            Self::Windows => (
                "Windows NT 10.0; Win64; x64",
                Some("Win32"),
                "Windows",
                "19.0.0",
                "x86",
            ),
            Self::MacOs => (
                "Macintosh; Intel Mac OS X 10_15_7",
                Some("MacIntel"),
                "macOS",
                "15.6.1",
                "arm",
            ),
        };
        let mut identity = json!({
            // The same string as in chromium.sh.
            "userAgent": format!(
                "Mozilla/5.0 ({system}) AppleWebKit/537.36 (KHTML, like Gecko) \
                 Chrome/{major}.0.0.0 Safari/537.36"
            ),
            "userAgentMetadata": {
                "brands": brands,
                "fullVersionList": full,
                "fullVersion": version,
                "platform": platform,
                "platformVersion": platform_version,
                "architecture": architecture,
                "bitness": "64",
                "model": "",
                "mobile": false,
                "wow64": false,
                "formFactors": ["Desktop"],
            },
        });
        if let Some(navigator) = navigator {
            identity["platform"] = navigator.into();
        }
        Some(identity)
    }
}

/// This machine's processor as Chromium names it in client hints.
fn native() -> &'static str {
    if cfg!(any(target_arch = "aarch64", target_arch = "arm")) {
        "arm"
    } else {
        "x86"
    }
}

/// The identity connection of one bot. It ends with the bot's Chrome.
#[derive(Default)]
pub(super) struct Sidecar {
    /// Ends with `None` when Chrome closed the connection.
    task: Option<JoinHandle<Option<()>>>,
    acted: Arc<Notify>,
    failed: Option<Instant>,
}

/// Held during an action. Its end has the connection restore the platform.
#[must_use]
pub(super) struct Acting(Option<Arc<Notify>>);

impl Drop for Acting {
    fn drop(&mut self) {
        if let Some(acted) = &self.0 {
            acted.notify_one();
        }
    }
}

impl Sidecar {
    /// Before an action: starts the bot's Chrome on its blank page if it does
    /// not run and gives it the preset's identity. Does nothing without a
    /// preset or while the connection stands.
    pub(super) async fn ensure(&mut self, browser: &Browser, bot: i64) -> Acting {
        let Some(preset) = Preset::from_env() else {
            return Acting(None);
        };
        self.attach(preset, LIMIT, async {
            // `get cdp-url` alone does not start the browser. If it cannot
            // start, the action finds the same and reports it.
            let commands = [json!(["tab", "list"]), json!(["get", "cdp-url"])];
            let answers = browser.batch(bot, &commands, 2).await.ok()?;
            endpoint(&answers[1])
        })
        .await;
        Acting(Some(self.acted.clone()))
    }

    async fn attach(
        &mut self,
        preset: Preset,
        limit: Duration,
        endpoint: impl Future<Output = Option<Url>>,
    ) {
        if self.task.as_ref().is_some_and(|task| !task.is_finished())
            || self.failed.is_some_and(|at| at.elapsed() < PAUSE)
        {
            return;
        }
        let Some(endpoint) = endpoint.await else {
            return;
        };
        let deadline = Instant::now() + limit;
        let opened = timeout_at(deadline, async {
            let mut chrome = Connection::open(&endpoint).await?;
            let identity = chrome.identity(preset).await?;
            Some((chrome, identity))
        });
        let Ok(Some((chrome, identity))) = opened.await else {
            self.failed = Some(Instant::now());
            return;
        };
        self.failed = None;
        let (landed, wait) = oneshot::channel();
        self.task = Some(tokio::spawn(chrome.serve(
            identity,
            landed,
            self.acted.clone(),
        )));
        // An open tab that does not answer, or a Chrome that just closed,
        // does not keep the action from going on.
        let _landed = timeout_at(deadline, wait).await;
    }
}

/// The browser's debugger address in the answer to `get cdp-url`, only on
/// this machine.
fn endpoint(answer: &Value) -> Option<Url> {
    Url::parse(answer["cdpUrl"].as_str()?).ok().filter(|url| {
        url.scheme() == "ws"
            && url.host_str() == Some("127.0.0.1")
            && url.username().is_empty()
            && url.password().is_none()
            && url.path().starts_with("/devtools/browser/")
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Request<'a> {
    id: u64,
    method: &'static str,
    params: &'a Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    session_id: Option<&'a str>,
}

/// A tab whose `navigator.platform` this connection keeps.
struct Tab {
    target: String,
    /// Chrome's own session, which stays as long as the tab: the client hints
    /// and the frames hang on it.
    session: String,
    /// The session attached last.
    joined: Option<String>,
    since: Instant,
    /// When to join again without waiting for an action's end.
    due: Option<Instant>,
    /// agent-browser is attached and will not be again.
    settled: bool,
}

impl Tab {
    fn last(&self) -> &str {
        self.joined.as_deref().unwrap_or(&self.session)
    }
}

struct Connection {
    socket: WebSocketStream<TcpStream>,
    sent: u64,
}

impl Connection {
    async fn open(endpoint: &Url) -> Option<Self> {
        let address = (Ipv4Addr::LOCALHOST, endpoint.port()?);
        let stream = TcpStream::connect(address).await.ok()?;
        let (socket, _) = client_async(endpoint.as_str(), stream).await.ok()?;
        Some(Self { socket, sent: 0 })
    }

    /// Returns the request's ID, or `None` when the connection is gone.
    async fn send(
        &mut self,
        session_id: Option<&str>,
        method: &'static str,
        params: &Value,
    ) -> Option<u64> {
        self.sent += 1;
        let request = Request {
            id: self.sent,
            method,
            params,
            session_id,
        };
        let text = serde_json::to_string(&request).ok()?;
        self.socket.send(Message::Text(text.into())).await.ok()?;
        Some(self.sent)
    }

    /// The next answer or event, or `None` when the connection is gone.
    async fn next(&mut self) -> Option<Value> {
        loop {
            if let Message::Text(text) = self.socket.next().await?.ok()?
                && let Ok(message) = serde_json::from_str(&text)
            {
                return Some(message);
            }
        }
    }

    /// The result of one request; `None` also when Chrome refuses it.
    async fn call(
        &mut self,
        session: Option<&str>,
        method: &'static str,
        params: Value,
    ) -> Option<Value> {
        let id = self.send(session, method, &params).await?;
        loop {
            let mut message = self.next().await?;
            if message["id"] == id {
                return message.get_mut("result").map(Value::take);
            }
        }
    }

    /// Reads the running Chromium's version and, on a hidden page of its own,
    /// its brands: no document of the bot takes part. Chrome also closes that
    /// page when the connection ends.
    async fn identity(&mut self, preset: Preset) -> Option<Value> {
        let version = self.call(None, "Browser.getVersion", json!({})).await?;
        let page = json!({"url": OWN_PAGE, "hidden": true});
        let page = self.call(None, "Target.createTarget", page).await?;
        let page = page["targetId"].as_str()?;
        let attach = json!({"targetId": page, "flatten": true});
        let session = self.call(None, "Target.attachToTarget", attach).await?;
        let session = session["sessionId"].as_str()?;
        let brands = loop {
            let read = json!({"expression": BRANDS, "returnByValue": true});
            // Until the page has loaded there are none, or the document they
            // were asked of is replaced. The caller limits the time.
            if let Some(mut answer) = self.call(Some(session), "Runtime.evaluate", read).await
                && answer["result"]["value"].is_array()
            {
                break answer["result"]["value"].take();
            }
            sleep(Duration::from_millis(20)).await;
        };
        self.call(None, "Target.closeTarget", json!({"targetId": page}))
            .await?;
        preset.identity(version["product"].as_str()?, &brands)
    }

    /// Gives every target `identity` until Chrome closes the connection.
    /// `landed` resolves once the tabs already open have it, and `acted`
    /// tells the end of every action.
    async fn serve(
        mut self,
        identity: Value,
        landed: oneshot::Sender<()>,
        acted: Arc<Notify>,
    ) -> Option<()> {
        let mut landed = Some(landed);
        let nested = json!({"autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true});
        // Frames and dedicated workers come through their page.
        let mut top = nested.clone();
        top["filter"] = json!([
            {"type": "page"}, {"type": "service_worker"}, {"type": "shared_worker"},
            {"exclude": true}
        ]);
        let first = self.send(None, "Target.setAutoAttach", &top).await?;
        // Chrome announces the open tabs before it answers `first`.
        let mut waiting = BTreeSet::from([first]);
        let mut tabs: Vec<Tab> = Vec::new();
        loop {
            let due = tabs.iter().filter_map(|tab| tab.due).min();
            let message = tokio::select! {
                message = self.next() => message?,
                () = acted.notified() => {
                    for tab in &mut tabs {
                        if tab.settled {
                            self.send(Some(tab.last()), PAGE_OVERRIDE, &identity).await?;
                        } else {
                            tab.settled = tab.since.elapsed() >= SETTLED;
                            self.join(&tab.target).await?;
                        }
                    }
                    continue;
                }
                () = async { sleep_until(due.unwrap_or_else(Instant::now)).await }, if due.is_some() => {
                    let now = Instant::now();
                    for tab in tabs.iter_mut().filter(|tab| tab.due.is_some_and(|due| due <= now)) {
                        let settled = tab.since + SETTLED;
                        tab.due = (now < settled).then_some(settled);
                        self.join(&tab.target).await?;
                    }
                    continue;
                }
            };
            // The action went on without an open tab that did not answer. It
            // may never do so, and must not make later tabs count as open.
            if landed.as_ref().is_some_and(oneshot::Sender::is_closed) {
                landed = None;
                waiting.clear();
            }
            let params = &message["params"];
            if message["method"] == "Target.attachedToTarget" {
                let Some(session) = params["sessionId"].as_str() else {
                    continue;
                };
                let kind = params["targetInfo"]["type"].as_str().unwrap_or_default();
                let target = params["targetInfo"]["targetId"]
                    .as_str()
                    .unwrap_or_default();
                if let Some(tab) = tabs.iter_mut().find(|tab| tab.target == target) {
                    self.take_over(tab, session, &identity).await?;
                    continue;
                }
                let id = self.adopt(session, kind, &identity, &nested).await?;
                if landed.is_some() {
                    waiting.insert(id);
                }
                if kind == "page" && identity.get("platform").is_some() {
                    let since = Instant::now();
                    // agent-browser is attached to the tabs already open.
                    let settled = landed.is_some();
                    tabs.push(Tab {
                        target: target.to_owned(),
                        session: session.to_owned(),
                        joined: None,
                        since,
                        due: (!settled).then_some(since + EARLY),
                        settled,
                    });
                }
            } else if message["method"] == "Target.detachedFromTarget" {
                tabs.retain(|tab| params["sessionId"] != tab.session);
            } else if let Some(id) = message["id"].as_u64() {
                waiting.remove(&id);
            }
            if waiting.is_empty()
                && let Some(landed) = landed.take()
            {
                // The action may have gone on already.
                let _ = landed.send(());
            }
        }
    }

    /// Asks for one more session with a tab. Chrome announces it like one it
    /// attached by itself.
    async fn join(&mut self, target: &str) -> Option<u64> {
        let params = json!({"targetId": target, "flatten": true});
        self.send(None, "Target.attachToTarget", &params).await
    }

    /// Makes `session` the last one of `tab`, instead of the one before.
    async fn take_over(&mut self, tab: &mut Tab, session: &str, identity: &Value) -> Option<()> {
        self.send(Some(session), PAGE_OVERRIDE, identity).await?;
        if let Some(old) = tab.joined.replace(session.to_owned()) {
            let old = json!({"sessionId": old});
            self.send(None, "Target.detachFromTarget", &old).await?;
            // Its end wiped the platform.
            self.send(Some(session), PAGE_OVERRIDE, identity).await?;
        }
        Some(())
    }

    /// Sends one target its identity and its release. Neither waits for an
    /// answer: a paused worker gives none, and Chrome keeps the order.
    /// Returns the override's ID.
    async fn adopt(
        &mut self,
        session: &str,
        kind: &str,
        identity: &Value,
        nested: &Value,
    ) -> Option<u64> {
        let method = if kind.ends_with("worker") {
            "Network.setUserAgentOverride"
        } else {
            PAGE_OVERRIDE
        };
        let id = self.send(Some(session), method, identity).await?;
        self.send(Some(session), "Target.setAutoAttach", nested)
            .await?;
        self.send(Some(session), "Runtime.runIfWaitingForDebugger", &json!({}))
            .await?;
        Some(id)
    }
}

#[cfg(test)]
mod tests {
    use tokio::net::TcpListener;
    use tokio::time::timeout;
    use tokio_tungstenite::accept_async;

    use super::*;

    const SOON: Duration = Duration::from_secs(2);
    const BRIEF: Duration = Duration::from_millis(300);

    fn brands() -> Value {
        json!([{"brand": "Not A;Brand", "version": "8"}, {"brand": "Chromium", "version": "200"}])
    }

    #[test]
    fn every_part_of_a_preset_names_the_same_desktop_and_chromium() {
        for (preset, system, navigator, platform, version, architecture) in [
            (
                Preset::Linux,
                "(X11; Linux x86_64)",
                Value::Null,
                "Linux",
                "",
                native(),
            ),
            (
                Preset::Windows,
                "(Windows NT 10.0; Win64; x64)",
                json!("Win32"),
                "Windows",
                "19.0.0",
                "x86",
            ),
            (
                Preset::MacOs,
                "(Macintosh; Intel Mac OS X 10_15_7)",
                json!("MacIntel"),
                "macOS",
                "15.6.1",
                "arm",
            ),
        ] {
            let identity = preset
                .identity("Chrome/200.1.2345.67", &brands())
                .expect("identity");
            assert_eq!(
                identity["userAgent"],
                format!(
                    "Mozilla/5.0 {system} AppleWebKit/537.36 (KHTML, like Gecko) \
                     Chrome/200.0.0.0 Safari/537.36"
                )
            );
            assert_eq!(identity["platform"], navigator);
            assert_eq!(
                identity["userAgentMetadata"],
                json!({
                    "brands": brands(),
                    "fullVersionList": [
                        {"brand": "Not A;Brand", "version": "8.0.0.0"},
                        {"brand": "Chromium", "version": "200.1.2345.67"},
                    ],
                    "fullVersion": "200.1.2345.67",
                    "platform": platform,
                    "platformVersion": version,
                    "architecture": architecture,
                    "bitness": "64",
                    "model": "",
                    "mobile": false,
                    "wow64": false,
                    "formFactors": ["Desktop"],
                })
            );
        }
        assert_eq!(Preset::Linux.identity("Chrome", &brands()), None);
        assert_eq!(Preset::Linux.identity("Chrome/200.0.0.0", &json!([])), None);
    }

    #[test]
    fn only_a_local_browser_endpoint_is_used() {
        let accepts = |url: &str| endpoint(&json!({"cdpUrl": url})).is_some();
        assert!(accepts("ws://127.0.0.1:9222/devtools/browser/a"));
        for url in [
            "ws://example.com:9222/devtools/browser/a",
            "wss://127.0.0.1:9222/devtools/browser/a",
            "ws://user@127.0.0.1:9222/devtools/browser/a",
            "ws://127.0.0.1:9222/devtools/page/a",
        ] {
            assert!(!accepts(url), "{url}");
        }
    }

    /// The other end of one connection, playing Chrome.
    struct Chrome(WebSocketStream<TcpStream>);

    impl Chrome {
        async fn accept(listener: &TcpListener) -> Self {
            let (stream, _) = listener.accept().await.expect("connection");
            Self(accept_async(stream).await.expect("handshake"))
        }

        async fn say(&mut self, text: impl Into<String>) {
            let text = Message::Text(text.into().into());
            self.0.send(text).await.expect("sent");
        }

        async fn hear(&mut self) -> Value {
            let next = timeout(SOON, self.0.next()).await.expect("in time");
            let message = next.expect("open").expect("message");
            serde_json::from_slice(&message.into_data()).expect("json")
        }

        async fn answer(&mut self, method: &str, result: Value) -> Value {
            let request = self.hear().await;
            assert_eq!(request["method"], method);
            let reply = json!({"id": request["id"], "result": result});
            self.say(reply.to_string()).await;
            request
        }

        /// Everything up to the auto-attach request, which it returns
        /// unanswered. The own page's first document is not secure.
        async fn identify(&mut self) -> Value {
            let version = json!({"product": "Chrome/200.1.2345.67"});
            self.answer("Browser.getVersion", version).await;
            self.answer("Target.createTarget", json!({"targetId": "own"}))
                .await;
            self.answer("Target.attachToTarget", json!({"sessionId": "own"}))
                .await;
            for result in [json!({"type": "undefined"}), json!({"value": brands()})] {
                let read = self
                    .answer("Runtime.evaluate", json!({"result": result}))
                    .await;
                assert_eq!(read["sessionId"], "own");
            }
            let closed = self.answer("Target.closeTarget", json!({})).await;
            assert_eq!(closed["params"]["targetId"], "own");
            let attach = self.hear().await;
            assert_eq!(attach["method"], "Target.setAutoAttach");
            attach
        }

        async fn attached(&mut self, session: &str, kind: &str) {
            let event = json!({"method": "Target.attachedToTarget", "params": {
                "sessionId": session, "waitingForDebugger": true,
                "targetInfo": {"type": kind, "targetId": format!("{session}-target")}
            }});
            self.say(event.to_string()).await;
        }

        /// The three requests every target must get, the release last.
        async fn adopted(&mut self, session: &str, domain: &str) -> Value {
            let mut first = Value::Null;
            for method in [
                format!("{domain}.setUserAgentOverride"),
                "Target.setAutoAttach".to_owned(),
                "Runtime.runIfWaitingForDebugger".to_owned(),
            ] {
                let request = self.hear().await;
                assert_eq!(request["method"], method);
                assert_eq!(request["sessionId"], session);
                if first.is_null() {
                    first = request;
                }
            }
            first
        }
    }

    async fn listen() -> (TcpListener, Url) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("listen");
        let port = listener.local_addr().expect("address").port();
        let url = format!("ws://127.0.0.1:{port}/devtools/browser/test");
        (listener, Url::parse(&url).expect("url"))
    }

    #[tokio::test]
    async fn every_paused_target_is_released_whatever_chrome_answers() {
        let (listener, url) = listen().await;
        let mut sidecar = Sidecar::default();
        let play = async {
            let mut chrome = Chrome::accept(&listener).await;
            let attach = chrome.identify().await;
            assert_eq!(attach["params"]["waitForDebuggerOnStart"], true);
            chrome.attached("tab", "page").await;
            chrome
                .say(json!({"id": attach["id"], "result": {}}).to_string())
                .await;
            let request = chrome.adopted("tab", "Emulation").await;
            assert_eq!(request["params"]["platform"], "Win32");
            // A refused override counts as answered.
            let refused = json!({"id": request["id"], "error": {"code": -32000}});
            chrome.say(refused.to_string()).await;
            chrome
        };
        let ((), mut chrome) = tokio::join!(
            sidecar.attach(Preset::Windows, SOON, async { Some(url) }),
            play
        );

        for noise in [
            "not json",
            "[]",
            "7",
            r#"{"method":"Target.attachedToTarget"}"#,
            r#"{"method":"Target.somethingNew","params":{"sessionId":"x"}}"#,
            r#"{"id":99999,"error":{"message":"late"}}"#,
        ] {
            chrome.say(noise).await;
        }
        for (session, kind, domain) in [
            ("frame", "iframe", "Emulation"),
            ("worker", "worker", "Network"),
            ("service", "service_worker", "Network"),
            ("unknown", "something_new", "Emulation"),
        ] {
            chrome.attached(session, kind).await;
            chrome.adopted(session, domain).await;
        }
    }

    #[tokio::test]
    async fn an_attached_browser_costs_nothing_and_a_new_one_is_attached_again() {
        let (listener, url) = listen().await;
        let mut sidecar = Sidecar::default();
        for _ in 0..2 {
            let play = async {
                let mut chrome = Chrome::accept(&listener).await;
                let attach = chrome.identify().await;
                chrome
                    .say(json!({"id": attach["id"], "result": {}}).to_string())
                    .await;
                chrome
            };
            let endpoint = async { Some(url.clone()) };
            let ((), chrome) = tokio::join!(sidecar.attach(Preset::Linux, SOON, endpoint), play);
            let unused = async { unreachable!("asked for the endpoint again") };
            sidecar.attach(Preset::Linux, SOON, unused).await;

            // This Chrome exits.
            drop(chrome);
            let task = sidecar.task.as_mut().expect("attached");
            timeout(SOON, task).await.expect("ended").expect("no panic");
        }
    }

    #[tokio::test]
    async fn an_unresponsive_browser_delays_one_action_only_and_only_briefly() {
        // The connection is never accepted, so the handshake gets no answer.
        let (_listener, url) = listen().await;
        let mut sidecar = Sidecar::default();
        let endpoint = async { Some(url) };
        timeout(SOON, sidecar.attach(Preset::Linux, BRIEF, endpoint))
            .await
            .expect("gave up");
        assert!(sidecar.task.is_none());
        let unused = async { unreachable!("tried again at once") };
        sidecar.attach(Preset::Linux, BRIEF, unused).await;

        sidecar.failed = Instant::now().checked_sub(PAUSE);
        let mut tried = false;
        let endpoint = async {
            tried = true;
            None
        };
        sidecar.attach(Preset::Linux, BRIEF, endpoint).await;
        assert!(tried);
    }

    #[tokio::test]
    async fn a_tab_that_does_not_answer_keeps_the_connection_not_the_action() {
        let (listener, url) = listen().await;
        let mut sidecar = Sidecar::default();
        let play = async {
            let mut chrome = Chrome::accept(&listener).await;
            let attach = chrome.identify().await;
            chrome.attached("hung", "page").await;
            chrome
                .say(json!({"id": attach["id"], "result": {}}).to_string())
                .await;
            chrome.adopted("hung", "Emulation").await;
            chrome
        };
        let attached = sidecar.attach(Preset::MacOs, BRIEF, async { Some(url) });
        let ((), mut chrome) = timeout(SOON, async { tokio::join!(attached, play) })
            .await
            .expect("went on");
        // Nor do later tabs count as open ones, even if it never answers.
        let closed = json!({"method": "Target.detachedFromTarget", "params": {
            "sessionId": "hung", "targetId": "hung-target"
        }});
        chrome.say(closed.to_string()).await;
        chrome.attached("next", "page").await;
        chrome.adopted("next", "Emulation").await;
        let join = chrome.hear().await;
        assert_eq!(join["method"], "Target.attachToTarget");
        assert_eq!(join["params"]["targetId"], "next-target");
        assert!(sidecar.failed.is_none());
    }

    #[tokio::test]
    async fn the_platform_is_set_again_after_other_sessions_come_and_go() {
        let (listener, url) = listen().await;
        let mut sidecar = Sidecar::default();
        let play = async {
            let mut chrome = Chrome::accept(&listener).await;
            let attach = chrome.identify().await;
            chrome
                .say(json!({"id": attach["id"], "result": {}}).to_string())
                .await;
            chrome
        };
        let ((), mut chrome) = tokio::join!(
            sidecar.attach(Preset::Windows, SOON, async { Some(url) }),
            play
        );
        chrome.attached("first", "page").await;
        chrome.adopted("first", "Emulation").await;
        for (session, old) in [("second", None), ("third", Some("second"))] {
            let join = chrome.hear().await;
            assert_eq!(join["method"], "Target.attachToTarget");
            assert_eq!(join["params"]["targetId"], "first-target");
            let event = json!({"method": "Target.attachedToTarget", "params": {
                "sessionId": session, "targetInfo": {"type": "page", "targetId": "first-target"}
            }});
            chrome.say(event.to_string()).await;
            let set = chrome.hear().await;
            assert_eq!(set["method"], PAGE_OVERRIDE);
            assert_eq!(set["sessionId"], session);
            if let Some(old) = old {
                let detach = chrome.hear().await;
                assert_eq!(detach["method"], "Target.detachFromTarget");
                assert_eq!(detach["params"]["sessionId"], old);
                assert_eq!(chrome.hear().await, {
                    let mut again = set.clone();
                    again["id"] = (detach["id"].as_u64().unwrap_or_default() + 1).into();
                    again
                });
            }
        }

        // The first action's end joins once more, the next ones only repeat
        // the override, and a closed tab gets nothing.
        drop(Acting(Some(sidecar.acted.clone())));
        assert_eq!(chrome.hear().await["method"], "Target.attachToTarget");
        drop(Acting(Some(sidecar.acted.clone())));
        let set = chrome.hear().await;
        assert_eq!(set["method"], PAGE_OVERRIDE);
        assert_eq!(set["sessionId"], "third");
        let closed = json!({"method": "Target.detachedFromTarget", "params": {
            "sessionId": "first", "targetId": "first-target"
        }});
        chrome.say(closed.to_string()).await;
        chrome.attached("other", "iframe").await;
        chrome.adopted("other", "Emulation").await;
        drop(Acting(Some(sidecar.acted.clone())));
        assert!(timeout(BRIEF, chrome.0.next()).await.is_err());
    }
}
