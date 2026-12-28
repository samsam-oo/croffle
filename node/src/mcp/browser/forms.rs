//! Private, single-use form operation on the active agent-browser tab. Only
//! the tab list and the existing local Chrome endpoint come from the CLI.
//! No page, tool or viewer chooses code, a debugger command or a session.

use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use serde_json::{Map, Value, json};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::{Message, protocol::WebSocketConfig};
use tokio_tungstenite::{WebSocketStream, client_async_with_config};
use url::Url;

use super::page::escaped;
use super::{Browser, DIALOG, FAILED, dialog, web_url};
use crate::wire::MAX_TEXT as MAX_MESSAGE;

const FORM: &str = include_str!("form.js");
/// What the targets of a direct fill start with.
const DIRECT: &str = "@fill:";
const WORLD: &str = "croffle-private-form";
const MAX_REPLY: usize = 128 * 1024;
/// Time for Chrome to name the document of a tab and, for a form, to give
/// the isolated world. It does not answer at all while a dialog is open.
const ANSWER: Duration = Duration::from_secs(2);
/// Time for a direct fill, which the page's own handlers can hold up with a
/// dialog, for the Enter key that may follow it, and for a private POST,
/// whose request ends after 12 seconds.
const FILL: Duration = Duration::from_secs(5);
const POST: Duration = Duration::from_secs(15);

/// One private form operation. Borrows rather than copying the
/// secret-bearing tree into a debuggable action or a CLI command.
pub(super) struct Submission<'a> {
    pub(super) bot: i64,
    pub(super) origin: &'a str,
    pub(super) binding: &'a str,
    pub(super) inputs: &'a Value,
    /// Whether to submit the form after a direct fill.
    pub(super) submit: bool,
}

/// Validate independently of the engine.
pub(super) fn submission(args: &Map<String, Value>) -> Result<Submission<'_>, &'static str> {
    let bot = args.get("bot_id").and_then(Value::as_i64).ok_or(FAILED)?;
    let origin = args.get("origin").and_then(Value::as_str).ok_or(FAILED)?;
    let binding = args.get("binding").and_then(Value::as_str).ok_or(FAILED)?;
    let inputs = args.get("inputs").ok_or(FAILED)?;
    let pairs = inputs.as_array().ok_or(FAILED)?;
    let submit = match args.get("submit") {
        None => false,
        Some(Value::Bool(true)) => true,
        Some(_) => return Err(FAILED),
    };
    let url = web_url(origin)?;
    if args.len() != 4 + usize::from(submit)
        || binding.len() != 32
        || !binding.bytes().all(|byte| byte.is_ascii_hexdigit())
        || bot <= 0
        || url.scheme() != "https"
        || url.origin().ascii_serialization() != origin
        || !(1..=16).contains(&pairs.len())
    {
        return Err(FAILED);
    }
    let mut bytes = 0;
    for (index, pair) in pairs.iter().enumerate() {
        let [Value::String(target), Value::String(value)] =
            pair.as_array().ok_or(FAILED)?.as_slice()
        else {
            return Err(FAILED);
        };
        bytes += value.len();
        if !(1..=128).contains(&target.len())
            || target.chars().any(|c| c.is_whitespace() || c.is_control())
            // A private POST submits by itself.
            || (submit && !target.starts_with(DIRECT))
            || pairs[..index].iter().any(|other| other[0] == pair[0])
            || value.is_empty()
            || value.contains('\0')
            || bytes > 128 * 1024
        {
            return Err(FAILED);
        }
    }
    Ok(Submission {
        bot,
        origin,
        binding,
        inputs,
        submit,
    })
}

/// Only the random binding leaves the service. The complete action,
/// including its query, stays here with the document and form identity.
pub(super) struct Review {
    binding: String,
    target: String,
    loader: String,
    signature: String,
    created: Instant,
}

impl Review {
    pub(super) fn direct(&self, inputs: &Value) -> bool {
        inputs.as_array().is_some_and(|pairs| {
            pairs.iter().any(|pair| {
                pair[0]
                    .as_str()
                    .is_some_and(|target| target.starts_with(DIRECT))
            })
        })
    }

    pub(super) fn loader(&self) -> &str {
        &self.loader
    }

    pub(super) fn target(&self) -> &str {
        &self.target
    }

    pub(super) fn claim(slot: &mut Option<Self>, binding: &str) -> Result<Self, &'static str> {
        // A delayed submission must not consume a newer review.
        if slot.as_ref().is_none_or(|review| review.binding != binding) {
            return Err(FAILED);
        }
        slot.take()
            .filter(|review| review.created.elapsed() < Duration::from_secs(600))
            .ok_or(FAILED)
    }

    #[cfg(test)]
    pub(super) fn fixture() -> Self {
        Self::fixture_on("abcdef0123456789abcdef0123456789")
    }

    #[cfg(test)]
    pub(super) fn fixture_on(target: &str) -> Self {
        Self {
            binding: "b".repeat(32),
            target: target.into(),
            loader: "document".into(),
            signature: "form".into(),
            created: Instant::now(),
        }
    }
}

impl Browser {
    /// Identify the current top-level document without running a script,
    /// including after navigation to a page ineligible for private forms.
    pub(super) async fn active_loader(&self, bot: i64) -> Result<(String, String), &'static str> {
        let answers = self.active_tab(bot).await?;
        let active = Active::from_cli(&answers[0], &answers[1]).ok_or(FAILED)?;
        let (_, _, loader) = active.connect().await?;
        Ok((active.target.to_owned(), loader))
    }

    /// The answers that name the active tab and Chrome's endpoint. An open
    /// dialog is an error: Chrome would not answer anything about its page.
    async fn active_tab(&self, bot: i64) -> Result<Vec<Value>, &'static str> {
        let commands = [
            json!(["tab", "list"]),
            json!(["get", "cdp-url"]),
            json!(["dialog", "status"]),
        ];
        let answers = self.batch(bot, &commands, 2).await?;
        if answers.get(2).and_then(dialog).is_some() {
            return Err(DIALOG);
        }
        Ok(answers)
    }

    /// Whether the form was submitted, if that was asked for: empty,
    /// `submitted`, or `filled`.
    pub(super) async fn submit(
        &self,
        request: Submission<'_>,
        review: Review,
    ) -> Result<&'static str, &'static str> {
        let answers = self.active_tab(request.bot).await?;
        let active = Active::from_cli(&answers[0], &answers[1]).ok_or(FAILED)?;
        if active.url.origin().ascii_serialization() != request.origin
            || active.target != review.target
        {
            return Err(FAILED);
        }
        let (value, _) = active.invoke(Some((&review, &request))).await?;
        match (request.submit, value) {
            (false, Value::Bool(true)) => Ok(""),
            (true, Value::String(outcome)) => match outcome.as_str() {
                "submitted" => Ok("submitted"),
                "filled" => Ok("filled"),
                _ => Err(FAILED),
            },
            _ => Err(FAILED),
        }
    }
}

/// The header line of the private form targets on the page of a snapshot, and
/// the review that binds one operation to them. `document` is the one the
/// snapshot shows, unless the guard limited it. An unsupported page or a
/// missing debugger never prevents an ordinary snapshot. Include only
/// metadata from this very URL.
pub(super) async fn review(
    snapshot: &Value,
    tabs: &Value,
    endpoint: &Value,
    document: Option<&str>,
) -> Option<(String, Review)> {
    let nonempty = |value: &Value| value.as_array().is_some_and(|fields| !fields.is_empty());
    let active = Active::from_cli(tabs, endpoint)?;
    if snapshot["origin"] != active.url.as_str() {
        return None;
    }
    let (mut result, loader) = timeout(ANSWER, active.invoke(None)).await.ok()?.ok()?;
    if document.is_some_and(|document| document != loader)
        || !(nonempty(&result["targets"]) || nonempty(&result["direct"]))
    {
        return None;
    }
    let (Value::String(signature), Value::String(binding)) =
        (result["signature"].take(), result["binding"].take())
    else {
        return None;
    };
    #[derive(Serialize)]
    struct Header<'a> {
        origin: String,
        binding: &'a str,
        targets: &'a Value,
        #[serde(skip_serializing_if = "Option::is_none")]
        direct: Option<&'a Value>,
        /// This service can submit after a direct fill.
        #[serde(skip_serializing_if = "Option::is_none")]
        submit: Option<bool>,
    }
    let direct = result.get("direct").filter(|fields| nonempty(fields));
    let header = serde_json::to_string(&Header {
        origin: active.url.origin().ascii_serialization(),
        binding: &binding,
        targets: &result["targets"],
        direct,
        submit: direct.map(|_| true),
    })
    .ok()?;
    let header = format!("Croffle-private-form/1 {header}\n");
    // The header is all or nothing, and leaves the page at least half of the
    // response. 32 targets of each kind with the longest names fit.
    if escaped(&header) > MAX_MESSAGE / 2 {
        return None;
    }
    let review = Review {
        binding,
        target: active.target.to_owned(),
        loader,
        signature,
        created: Instant::now(),
    };
    Some((header, review))
}

/// The target and loader of the active document, when it is the one whose
/// URL a snapshot names. Runs no script.
pub(super) async fn document(
    snapshot: &Value,
    tabs: &Value,
    endpoint: &Value,
) -> Option<(String, String)> {
    let active = Active::from_cli(tabs, endpoint)?;
    if snapshot["origin"] != active.url.as_str() {
        return None;
    }
    let (_, _, loader) = active.connect().await.ok()?;
    Some((active.target.to_owned(), loader))
}

/// Never discover targets over the network or pick a tab by matching URL.
/// The CLI that owns this bot's profile names exactly one active page.
struct Active<'a> {
    port: u16,
    target: &'a str,
    url: Url,
}

impl<'a> Active<'a> {
    fn from_cli(tabs: &'a Value, endpoint: &Value) -> Option<Self> {
        let mut active = tabs["tabs"]
            .as_array()?
            .iter()
            .filter(|tab| tab["active"] == true);
        let tab = active.next()?;
        let target = tab["targetId"].as_str()?;
        let url = web_url(tab["url"].as_str()?).ok()?;
        let endpoint = Url::parse(endpoint["cdpUrl"].as_str()?).ok()?;
        if active.next().is_some()
            || tab["type"] != "page"
            || target.len() != 32
            || !target.bytes().all(|byte| byte.is_ascii_hexdigit())
            || endpoint.scheme() != "ws"
            || endpoint.host_str() != Some("127.0.0.1")
            || !endpoint.username().is_empty()
            || endpoint.password().is_some()
            || !endpoint.path().starts_with("/devtools/browser/")
        {
            return None;
        }
        Some(Self {
            port: endpoint.port()?,
            target,
            url,
        })
    }

    /// The connection to the page, and its frame and loader.
    async fn connect(&self) -> Result<(Page, String, String), &'static str> {
        timeout(ANSWER, self.open()).await.map_err(|_| FAILED)?
    }

    async fn open(&self) -> Result<(Page, String, String), &'static str> {
        // Directly address the active page on Chrome's *existing* ephemeral
        // loopback listener. No redirects, name resolution or port forwarding.
        let address = format!("ws://127.0.0.1:{}/devtools/page/{}", self.port, self.target);
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port))
            .await
            .map_err(|_| FAILED)?;
        let limits = WebSocketConfig::default()
            .max_frame_size(Some(MAX_REPLY))
            .max_message_size(Some(MAX_REPLY));
        let (socket, _) = client_async_with_config(address, stream, Some(limits))
            .await
            .map_err(|_| FAILED)?;
        let mut page = Page {
            socket,
            world: None,
        };
        let mut tree = page.command(1, "Page.getFrameTree", json!({})).await?;
        let frame = &mut tree["frameTree"]["frame"];
        let Value::String(loader) = frame["loaderId"].take() else {
            return Err(FAILED);
        };
        let Value::String(frame_id) = frame["id"].take() else {
            return Err(FAILED);
        };
        if loader.is_empty()
            || frame_id.is_empty()
            || frame.get("parentId").is_some()
            || frame.get("unreachableUrl").is_some()
            || frame["securityOrigin"] != self.url.origin().ascii_serialization()
            || frame["url"] != self.url[..url::Position::AfterQuery]
        {
            return Err(FAILED);
        }
        Ok((page, frame_id, loader))
    }

    async fn invoke(
        &self,
        submission: Option<(&Review, &Submission<'_>)>,
    ) -> Result<(Value, String), &'static str> {
        let direct = submission.is_some_and(|(review, request)| review.direct(request.inputs));
        let (mut page, unique, loader) = timeout(ANSWER, self.world(submission, direct))
            .await
            .map_err(|_| FAILED)??;
        let origin = self.url.origin().ascii_serialization();
        let invocation = |inputs, submit| Invocation {
            unique_context_id: &unique,
            function_declaration: FORM,
            arguments: Arguments(
                Argument {
                    value: origin.as_str(),
                },
                Argument {
                    value: self.url.as_str(),
                },
                Argument {
                    // Direct reviews hold DOM references in this isolated
                    // world. POST instead re-derives its detached entry list.
                    value: submission.map(|(review, _)| {
                        if direct {
                            review.binding.as_str()
                        } else {
                            review.signature.as_str()
                        }
                    }),
                },
                Argument { value: inputs },
                Argument { value: submit },
            ),
            await_promise: true,
            return_by_value: true,
            silent: true,
        };
        let limit = if direct { FILL } else { POST };
        let submit = submission.is_some_and(|(_, request)| request.submit);
        let call = invocation(
            submission.map(|(_, request)| request.inputs),
            submit.then_some("submit"),
        );
        let value = timeout(limit, page.call(6, call))
            .await
            .map_err(|_| FAILED)??;
        if !submit || value != "enter" {
            return Ok((value, loader));
        }
        // No button to press: the last filled field, which has the focus,
        // gets a real Enter key, which `form.js` lets reach no other.
        let rest = async {
            for (id, key) in [(7, "keyDown"), (8, "keyUp")] {
                // Only what came of it matters, and is asked below. A new
                // page need not acknowledge the key.
                let _pressed = page.command(id, "Input.dispatchKeyEvent", enter(key)).await;
            }
            match page.call(9, invocation(None, Some("entered"))).await {
                // The world that knew is gone. Only a new document in this
                // tab proves that the key led somewhere.
                Err(_) => {
                    let current = page.command(10, "Page.getFrameTree", json!({})).await?;
                    match current["frameTree"]["frame"]["loaderId"].as_str() {
                        Some(current) if current != loader => Ok("submitted".into()),
                        _ => Err(FAILED),
                    }
                }
                outcome => outcome,
            }
        };
        let value = timeout(FILL, rest).await.map_err(|_| FAILED)??;
        Ok((value, loader))
    }

    /// The connection to the page, its isolated world, and its loader.
    async fn world(
        &self,
        submission: Option<(&Review, &Submission<'_>)>,
        direct: bool,
    ) -> Result<(Page, String, String), &'static str> {
        if self.url.scheme() != "https" {
            return Err(FAILED);
        }
        let (mut page, frame_id, loader) = self.connect().await?;
        if submission.is_some_and(|(review, _)| review.loader != loader) {
            return Err(FAILED);
        }
        let origin = self.url.origin().ascii_serialization();
        page.command(2, "Runtime.enable", json!({})).await?;
        let created = page
            .command(
                3,
                "Page.createIsolatedWorld",
                json!({
                    "frameId": frame_id, "worldName": WORLD
                }),
            )
            .await?;
        // Numeric context IDs can be reused across navigations. Bind the
        // call to this exact world and fail closed on a document switch.
        let mut context = page.world.take().ok_or(FAILED)?;
        if context["id"] != created["executionContextId"]
            || context["auxData"]["frameId"] != frame_id
        {
            return Err(FAILED);
        }
        let Value::String(unique) = context["uniqueId"].take() else {
            return Err(FAILED);
        };
        // The tab could have navigated between getFrameTree and creation
        // of the isolated context. Bind both ends of that interval.
        let current = page.command(4, "Page.getFrameTree", json!({})).await?;
        let current = &current["frameTree"]["frame"];
        if current["id"] != frame_id
            || current["loaderId"] != loader
            || current["securityOrigin"] != origin
        {
            return Err(FAILED);
        }
        if submission.is_some() && !direct {
            // A worker may claim the client even after a synchronous check
            // of navigator.serviceWorker.controller. Bypass at dispatch too.
            page.command(5, "Network.setBypassServiceWorker", json!({"bypass": true}))
                .await?;
        }
        Ok((page, unique, loader))
    }
}

fn enter(kind: &str) -> Value {
    let mut key = json!({
        "type": kind, "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13
    });
    if kind == "keyDown" {
        key["text"] = "\r".into();
    }
    key
}

// Serialize borrowed values straight into the private debugger message,
// never a debuggable action, a second JSON tree or executable source.
#[derive(Serialize)]
struct Argument<T> {
    value: T,
}

#[derive(Serialize)]
struct Arguments<'a>(
    Argument<&'a str>,
    Argument<&'a str>,
    Argument<Option<&'a str>>,
    Argument<Option<&'a Value>>,
    Argument<Option<&'static str>>,
);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Invocation<'a> {
    unique_context_id: &'a str,
    function_declaration: &'static str,
    arguments: Arguments<'a>,
    await_promise: bool,
    return_by_value: bool,
    silent: bool,
}

/// A one-operation connection. Discard every unsolicited event except the
/// isolated world's identity; never relay exception details or protocol text.
struct Page {
    socket: WebSocketStream<TcpStream>,
    world: Option<Value>,
}

impl Page {
    /// What the function returned.
    async fn call(&mut self, id: u8, call: Invocation<'_>) -> Result<Value, &'static str> {
        let mut answer = self.command(id, "Runtime.callFunctionOn", call).await?;
        if answer.get("exceptionDetails").is_some() {
            return Err(FAILED);
        }
        answer
            .pointer_mut("/result/value")
            .map(Value::take)
            .ok_or(FAILED)
    }

    async fn command(
        &mut self,
        id: u8,
        method: &'static str,
        params: impl Serialize,
    ) -> Result<Value, &'static str> {
        #[derive(Serialize)]
        struct Request<P> {
            id: u8,
            method: &'static str,
            params: P,
        }
        let text = serde_json::to_string(&Request { id, method, params }).map_err(|_| FAILED)?;
        self.socket
            .send(Message::Text(text.into()))
            .await
            .map_err(|_| FAILED)?;
        while let Some(Ok(Message::Text(text))) = self.socket.next().await {
            let mut reply: Value = serde_json::from_str(&text).map_err(|_| FAILED)?;
            if reply["id"] == id {
                return reply.get_mut("result").map(Value::take).ok_or(FAILED);
            }
            if reply["method"] == "Runtime.executionContextCreated" {
                let context = &mut reply["params"]["context"];
                if context["name"] == WORLD && context["auxData"]["isDefault"] == false {
                    self.world = Some(context.take());
                }
            }
        }
        Err(FAILED)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_malformed_private_requests() {
        let valid = json!({"bot_id": 1, "origin": "https://example.com", "binding":"a".repeat(32), "inputs": [["a", "one"], ["b", "two"]]});
        let accepts = |args: &Value| submission(args.as_object().expect("object")).is_ok();
        assert!(accepts(&valid));
        for (key, value) in [
            ("bot_id", json!(0)),
            ("binding", json!("")),
            ("binding", json!("z".repeat(32))),
            ("script", json!("bad")),
            ("origin", json!("https://example.com/")),
            ("origin", json!("https://127.0.0.1")),
            ("origin", json!("https://example.com:443")),
            ("origin", json!("http://example.com")),
            ("inputs", json!([])),
            ("inputs", json!([["a", "1"], ["a", "2"]])),
            ("inputs", json!([["a b", "value"]])),
            ("inputs", json!([["a", "\0"]])),
            ("inputs", json!([["a", ""], ["b", "value"]])),
            ("inputs", json!([["a", "1"], ["b", "x".repeat(128 * 1024)]])),
        ] {
            let mut bad = valid.clone();
            bad[key] = value;
            assert!(!accepts(&bad));
        }
    }

    #[test]
    fn submits_only_after_a_direct_fill() {
        let request = |inputs: Value, submit: Value| {
            json!({"bot_id": 1, "origin": "https://example.com", "binding": "a".repeat(32),
                "inputs": inputs, "submit": submit})
        };
        let direct = json!([["@fill:1", "one"], ["@fill:2", "two"]]);
        let valid = request(direct.clone(), json!(true));
        let submits = |args: &Value| {
            submission(args.as_object().expect("object")).is_ok_and(|request| request.submit)
        };
        assert!(submits(&valid));
        let mut extra = valid.clone();
        extra["script"] = json!("bad");
        for bad in [
            request(json!([["account", "one"]]), json!(true)),
            request(json!([["@fill:1", "one"], ["account", "two"]]), json!(true)),
            request(direct.clone(), json!(false)),
            request(direct.clone(), json!(null)),
            request(direct, json!("true")),
            extra,
        ] {
            assert!(submission(bad.as_object().expect("object")).is_err());
        }
    }

    #[test]
    fn a_review_cannot_be_replayed_or_consume_a_different_snapshot() {
        let mut slot = Some(Review::fixture());
        assert!(Review::claim(&mut slot, &"a".repeat(32)).is_err());
        let binding = "b".repeat(32);
        assert!(Review::claim(&mut slot, &binding).is_ok());
        assert!(Review::claim(&mut slot, &binding).is_err());
    }

    /// Asks a stand-in for Chrome to submit after a direct fill. It answers
    /// the two calls of the form function with `calls`, `None` being an error,
    /// and names `after` as the document from then on, or hangs up. Returns
    /// the outcome and the methods it was asked for once the values were in.
    async fn submitted(
        calls: [Option<&'static str>; 2],
        after: Option<&'static str>,
    ) -> (Result<Value, &'static str>, Vec<String>) {
        use tokio::net::TcpListener;
        use tokio_tungstenite::accept_async;

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("listen");
        let port = listener.local_addr().expect("address").port();
        let chrome = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("connection");
            let mut socket = accept_async(stream).await.expect("handshake");
            let mut calls = calls.into_iter();
            let mut asked = Vec::new();
            while let Some(Ok(Message::Text(text))) = socket.next().await {
                let request: Value = serde_json::from_str(&text).expect("json");
                let method = request["method"].as_str().expect("method").to_owned();
                let done = calls.len() == 0;
                let mut reply = json!({"result": {}});
                match method.as_str() {
                    "Page.getFrameTree" if done && after.is_none() => break,
                    "Page.getFrameTree" => {
                        reply["result"] = json!({"frameTree": {"frame": {
                            "id": "frame", "url": "https://example.com/",
                            "securityOrigin": "https://example.com",
                            "loaderId": after.filter(|_| done).unwrap_or("document"),
                        }}});
                    }
                    "Page.createIsolatedWorld" => {
                        let world = json!({
                            "method": "Runtime.executionContextCreated",
                            "params": {"context": {
                                "id": 1, "uniqueId": "world", "name": WORLD,
                                "auxData": {"isDefault": false, "frameId": "frame"}
                            }}
                        });
                        let world = Message::Text(world.to_string().into());
                        socket.send(world).await.expect("event");
                        reply["result"] = json!({"executionContextId": 1});
                    }
                    "Runtime.callFunctionOn" => match calls.next().flatten() {
                        Some(value) => reply["result"] = json!({"result": {"value": value}}),
                        None => reply = json!({"error": {"message": "navigated"}}),
                    },
                    _ => {}
                }
                if calls.len() < 2 {
                    asked.push(method);
                }
                reply["id"] = request["id"].clone();
                let reply = Message::Text(reply.to_string().into());
                socket.send(reply).await.expect("reply");
            }
            asked
        });
        let args = json!({"bot_id": 1, "origin": "https://example.com",
            "binding": "b".repeat(32), "inputs": [["@fill:1", "private"]], "submit": true});
        let request = submission(args.as_object().expect("object")).expect("valid");
        let active = Active {
            port,
            target: "abcdef0123456789abcdef0123456789",
            url: Url::parse("https://example.com/").expect("url"),
        };
        let review = Review::fixture();
        let outcome = active.invoke(Some((&review, &request))).await;
        let asked = chrome.await.expect("chrome");
        (outcome.map(|(value, _)| value), asked)
    }

    #[tokio::test]
    async fn a_lost_reply_is_no_submission_unless_enter_led_to_a_new_document() {
        const CALL: &str = "Runtime.callFunctionOn";
        const KEY: &str = "Input.dispatchKeyEvent";
        const TREE: &str = "Page.getFrameTree";
        for answer in ["submitted", "filled"] {
            let (outcome, asked) = submitted([Some(answer), None], None).await;
            assert_eq!(outcome, Ok(answer.into()));
            assert_eq!(asked, [CALL]);
            let (outcome, asked) = submitted([Some("enter"), Some(answer)], None).await;
            assert_eq!(outcome, Ok(answer.into()));
            assert_eq!(asked, [CALL, KEY, KEY, CALL]);
        }
        let (outcome, asked) = submitted([None, None], Some("next")).await;
        assert_eq!(outcome, Err(FAILED));
        assert_eq!(asked, [CALL]);
        for (after, expected) in [
            (Some("next"), Ok("submitted".into())),
            (Some("document"), Err(FAILED)),
            (None, Err(FAILED)),
        ] {
            let (outcome, asked) = submitted([Some("enter"), None], after).await;
            assert_eq!(outcome, expected);
            assert_eq!(asked[..4], [CALL, KEY, KEY, CALL]);
            assert!(asked[4..].iter().all(|method| method == TREE));
        }
    }

    #[test]
    fn guard_every_direct_attempt_even_if_a_mixed_request_will_be_refused() {
        let review = Review::fixture();
        assert!(!review.direct(&json!([["account", "@fill:1"]])));
        assert!(review.direct(&json!([["@fill:1", "example"]])));
        assert!(review.direct(&json!([["account", "a"], ["@fill:2", "b"]])));
    }

    #[test]
    fn selects_only_the_active_local_chrome_page() {
        let page = json!({"active":true,"type":"page","targetId":"a".repeat(32),"url":"https://example.com/"});
        let mut tabs = json!({"tabs":[page]});
        let local = json!({"cdpUrl":"ws://127.0.0.1:9222/devtools/browser/test"});
        assert!(Active::from_cli(&tabs, &local).is_some());
        let external = json!({"cdpUrl":"ws://example.com:9222/devtools/browser/test"});
        assert!(Active::from_cli(&tabs, &external).is_none());
        for (key, bad) in [
            ("targetId", json!("../other")),
            ("type", json!("iframe")),
            ("active", json!(false)),
        ] {
            let mut other = tabs.clone();
            other["tabs"][0][key] = bad;
            assert!(Active::from_cli(&other, &local).is_none());
        }
        tabs["tabs"] = json!([page, page]);
        assert!(Active::from_cli(&tabs, &local).is_none());
    }
}
