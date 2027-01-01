//! Private, single-use form operation on the active agent-browser tab. Only
//! the tab list and the existing local Chrome endpoint come from the CLI.
//! No page, tool or viewer chooses code, a debugger command or a session.
//!
//! Where the page itself has no field to sign in with, one frame in it that
//! does takes its place: the header and the review are about that frame, its
//! site and its document, whatever the page around it is.

use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use futures_util::future::try_join_all;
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
/// The element of one of the frames that `form.js` counted in the same world.
const ELEMENT: &str = "function (index) {
  return globalThis[Symbol.for('croffle.privateForm')].frames[index];
}";
/// How deep in the page, and how many, the visible frames may be that are
/// looked into. Of any more, nobody could say that only one has the fields.
const MAX_DEPTH: usize = 3;
const MAX_FRAMES: usize = 8;
const MAX_REPLY: usize = 128 * 1024;
/// Time for Chrome to name the document of a tab, for a form to give the
/// isolated world, and to find the fields, in frames too. It does not answer
/// at all while a dialog is open.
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
    if args.len() != 4 + usize::from(submit) + usize::from(args.contains_key("proxy"))
        || binding.len() != 32
        || !binding.bytes().all(|byte| byte.is_ascii_hexdigit())
        || bot <= 0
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
    /// The document of the page, also when the fields are in a frame.
    loader: String,
    frame: Option<Reviewed>,
    signature: String,
    /// The direct targets that take a password.
    passwords: Vec<String>,
    created: Instant,
}

/// The document in a frame that has the fields.
struct Reviewed {
    frame: Frame,
    loader: String,
    /// Its URL, and so its origin.
    href: String,
}

impl Review {
    /// The targets and values of `inputs` that go into the page itself.
    pub(super) fn filled(inputs: &Value) -> impl Iterator<Item = (&str, &str)> {
        inputs
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|pair| Some((pair[0].as_str()?, pair[1].as_str()?)))
            .filter(|(target, _)| target.starts_with(DIRECT))
    }

    pub(super) fn password(&self, target: &str) -> bool {
        self.passwords.iter().any(|password| password == target)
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
        Self::fixture_of(&Value::Null)
    }

    /// The review of a page with the `direct` targets.
    #[cfg(test)]
    pub(super) fn fixture_of(direct: &Value) -> Self {
        Self {
            binding: "b".repeat(32),
            target: "abcdef0123456789abcdef0123456789".into(),
            loader: "document".into(),
            frame: None,
            signature: "form".into(),
            passwords: passwords(direct),
            created: Instant::now(),
        }
    }
}

/// The targets of the `direct` fields that take a password.
fn passwords(direct: &Value) -> Vec<String> {
    direct
        .as_array()
        .into_iter()
        .flatten()
        .filter(|field| field["type"] == "password" || field["role"] == "password")
        .filter_map(|field| field["target"].as_str().map(str::to_owned))
        .collect()
}

impl Browser {
    /// Whether the form was submitted, if that was asked for: empty,
    /// `submitted`, or `filled`.
    pub(super) async fn submit(
        &self,
        request: Submission<'_>,
        review: Review,
    ) -> Result<&'static str, &'static str> {
        let commands = [
            json!(["tab", "list"]),
            json!(["get", "cdp-url"]),
            json!(["dialog", "status"]),
        ];
        let answers = self.batch(request.bot, &commands, 2).await?;
        // Chrome would not answer anything about its page.
        if answers.get(2).and_then(dialog).is_some() {
            return Err(DIALOG);
        }
        let active = Active::from_cli(&answers[0], &answers[1]).ok_or(FAILED)?;
        if active.target != review.target {
            return Err(FAILED);
        }
        let value = active.submit(&review, &request).await?;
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
/// the review that binds one operation to them. `document` is the loader of
/// the one the snapshot shows. An unsupported page or a missing debugger
/// never prevents an ordinary snapshot. Include only metadata from this very
/// URL, or from a frame on it.
pub(super) async fn review(
    snapshot: &Value,
    tabs: &Value,
    endpoint: &Value,
    document: &str,
) -> Option<(String, Review)> {
    let nonempty = |value: &Value| value.as_array().is_some_and(|fields| !fields.is_empty());
    let active = Active::from_cli(tabs, endpoint)?;
    if snapshot["origin"] != active.url.as_str() {
        return None;
    }
    let Fields {
        frame,
        document:
            Document {
                loader,
                href,
                origin,
                ..
            },
        mut result,
        ..
    } = active.discover(document).await.ok()?;
    if !(nonempty(&result["targets"]) || nonempty(&result["direct"])) {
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
        origin,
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
        loader: document.to_owned(),
        frame: frame.map(|frame| Reviewed {
            frame,
            loader,
            href,
        }),
        signature,
        passwords: passwords(&result["direct"]),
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
    let document = timeout(ANSWER, active.open()).await.ok()?.ok()?;
    Some((active.target.to_owned(), document.loader))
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

    /// The page's own document.
    async fn open(&self) -> Result<Document, &'static str> {
        let mut page = Page::open(self.port, self.target).await?;
        let tree = page.tree().await?;
        let frame = &tree["frame"];
        if frame.get("parentId").is_some() || frame["url"] != self.url[..url::Position::AfterQuery]
        {
            return Err(FAILED);
        }
        Document::new(page, frame, self.url.to_string()).ok_or(FAILED)
    }

    /// The document of the page with the `loader`, or the one `frame` on it
    /// has now, unless that is of a kind that has no private forms.
    async fn document(
        &self,
        loader: &str,
        frame: Option<&Frame>,
    ) -> Result<Option<Document>, &'static str> {
        let top = self.open().await?;
        if top.loader != loader {
            return Err(FAILED);
        }
        let Some(frame) = frame else {
            return Ok(Some(top));
        };
        let mut page = top.page;
        for target in &frame.targets {
            page.attach(target).await?;
            page = Page::open(self.port, target).await?;
        }
        let tree = page.tree().await?;
        let frame = find(&tree, &frame.id).ok_or(FAILED)?;
        let part = |name: &str| frame[name].as_str().unwrap_or_default();
        let href = format!("{}{}", part("url"), part("urlFragment"));
        // Never HTTP and HTTPS on one page: `form.js` refuses HTTPS there too.
        Ok(web_url(&href)
            .ok()
            .filter(|url| url.scheme() == self.url.scheme())
            .and_then(|_| Document::new(page, frame, href)))
    }

    /// The fields of the page or, where it has none to sign in with, of the
    /// only frame that does.
    async fn discover(&self, loader: &str) -> Result<Fields, &'static str> {
        let start = Instant::now();
        let mut top = timeout(ANSWER, self.look(loader, None))
            .await
            .map_err(|_| FAILED)??
            .ok_or(FAILED)?;
        if top.sign_in() || top.frames() == 0 {
            return Ok(top);
        }
        let rest = ANSWER.saturating_sub(start.elapsed());
        match timeout(rest, self.search(loader, &mut top)).await {
            Ok(Ok(Some(fields))) => Ok(fields),
            _ => Ok(top),
        }
    }

    /// Looks into the visible frames, all of one level at a time. One that
    /// can't be looked into may have the fields too, which is an error.
    async fn search(&self, loader: &str, top: &mut Fields) -> Result<Option<Fields>, &'static str> {
        let mut found = Vec::new();
        let mut looked = 0;
        let mut frames = top.children().await?;
        for depth in 1.. {
            looked += frames.len();
            if frames.is_empty() || looked > MAX_FRAMES {
                break;
            }
            let looks = frames.drain(..).map(|frame| self.look(loader, Some(frame)));
            for mut fields in try_join_all(looks).await?.into_iter().flatten() {
                if depth < MAX_DEPTH {
                    frames.extend(fields.children().await?);
                }
                if fields.sign_in() {
                    found.push(fields);
                }
            }
        }
        Ok(found
            .pop()
            .filter(|_| found.is_empty() && looked <= MAX_FRAMES))
    }

    /// The fields of one document.
    async fn look(
        &self,
        loader: &str,
        frame: Option<Frame>,
    ) -> Result<Option<Fields>, &'static str> {
        let Some(mut document) = self.document(loader, frame.as_ref()).await? else {
            return Ok(None);
        };
        let world = document.world().await?;
        let call = Invocation::new(
            &world,
            (&document.origin, &document.href, frame.is_some()),
            None,
            None,
            None,
        );
        let result = document.page.call(call).await?;
        Ok(Some(Fields {
            frame,
            document,
            world,
            result,
        }))
    }

    /// What `form.js` answered to the values of `request`.
    async fn submit(
        &self,
        review: &Review,
        request: &Submission<'_>,
    ) -> Result<Value, &'static str> {
        let direct = Review::filled(request.inputs).next().is_some();
        let reviewed = review.frame.as_ref();
        if reviewed.is_some() && !direct {
            return Err(FAILED);
        }
        let open = async {
            let frame = reviewed.map(|reviewed| &reviewed.frame);
            let mut document = self.document(&review.loader, frame).await?.ok_or(FAILED)?;
            if document.origin != request.origin
                || reviewed.is_some_and(|reviewed| {
                    reviewed.loader != document.loader || reviewed.href != document.href
                })
            {
                return Err(FAILED);
            }
            let world = document.world().await?;
            if !direct {
                // A worker may claim the client even after a synchronous check
                // of navigator.serviceWorker.controller. Bypass at dispatch too.
                let bypass = json!({"bypass": true});
                document
                    .page
                    .command("Network.setBypassServiceWorker", bypass)
                    .await?;
            }
            Ok((document, world))
        };
        let (mut document, world) = timeout(ANSWER, open).await.map_err(|_| FAILED)??;
        let place = (
            document.origin.as_str(),
            document.href.as_str(),
            reviewed.is_some(),
        );
        // Direct reviews hold DOM references in this isolated world. POST
        // instead re-derives its detached entry list.
        let binding = if direct {
            &review.binding
        } else {
            &review.signature
        };
        let page = &mut document.page;
        let submit = request.submit.then_some("submit");
        let call = Invocation::new(&world, place, Some(binding), Some(request.inputs), submit);
        let limit = if direct { FILL } else { POST };
        let value = timeout(limit, page.call(call))
            .await
            .map_err(|_| FAILED)??;
        if !request.submit || value != "enter" {
            return Ok(value);
        }
        // No button to press: the last filled field, which has the focus,
        // gets a real Enter key, which `form.js` lets reach no other.
        let rest = async {
            for key in ["keyDown", "keyUp"] {
                // Only what came of it matters, and is asked below. A new
                // page need not acknowledge the key.
                let _pressed = page.command("Input.dispatchKeyEvent", enter(key)).await;
            }
            let call = Invocation::new(&world, place, Some(binding), None, Some("entered"));
            match page.call(call).await {
                // The world that knew is gone. Only a new document in this
                // tab or frame proves that the key led somewhere.
                Err(_) => {
                    let tree = page.tree().await?;
                    let current = find(&tree, &page.frame).ok_or(FAILED)?;
                    match current["loaderId"].as_str() {
                        Some(current) if current != document.loader => Ok("submitted".into()),
                        _ => Err(FAILED),
                    }
                }
                outcome => outcome,
            }
        };
        timeout(FILL, rest).await.map_err(|_| FAILED)?
    }
}

/// A frame on the page, found through the element that shows it.
struct Frame {
    /// The way to its process: the frames, each in the one before, that have
    /// one of their own. Empty if the page's has it too.
    targets: Vec<String>,
    id: String,
}

/// What `form.js` found in a document.
struct Fields {
    /// `None` for the page itself.
    frame: Option<Frame>,
    document: Document,
    world: String,
    result: Value,
}

impl Fields {
    /// Whether one of them is there to sign in with.
    fn sign_in(&self) -> bool {
        self.result["direct"]
            .as_array()
            .is_some_and(|fields| fields.iter().any(|field| field.get("role").is_some()))
    }

    /// How many visible frames the document has.
    fn frames(&self) -> u64 {
        self.result["frames"].as_u64().unwrap_or_default()
    }

    /// Those frames.
    async fn children(&mut self) -> Result<Vec<Frame>, &'static str> {
        let frames = self.frames();
        let page = &mut self.document.page;
        let mut ids = Vec::new();
        for index in 0..frames {
            let element = json!({
                "uniqueContextId": self.world, "functionDeclaration": ELEMENT,
                "arguments": [{"value": index}], "silent": true
            });
            let mut element = page.command("Runtime.callFunctionOn", element).await?;
            let object = json!({"objectId": element["result"]["objectId"].take()});
            let mut node = page.command("DOM.describeNode", object).await?;
            let Value::String(id) = node["node"]["frameId"].take() else {
                return Err(FAILED);
            };
            ids.push(id);
        }
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let tree = page.tree().await?;
        let frame = |id: String| {
            let own = self.frame.as_ref().map(|frame| frame.targets.as_slice());
            let mut targets = own.unwrap_or_default().to_vec();
            if find(&tree, &id).is_none() {
                targets.push(id.clone());
            }
            Frame { targets, id }
        };
        Ok(ids.into_iter().map(frame).collect())
    }
}

/// The frame `id` in a frame tree. One with a process of its own is not in
/// the tree of the frame around it.
fn find<'a>(tree: &'a Value, id: &str) -> Option<&'a Value> {
    if tree["frame"]["id"] == id {
        return Some(&tree["frame"]);
    }
    let children = tree["childFrames"].as_array()?;
    children.iter().find_map(|child| find(child, id))
}

/// The document in a page or a frame, and the connection to it.
struct Document {
    page: Page,
    loader: String,
    href: String,
    origin: String,
}

impl Document {
    /// `None` for an error page, and one whose origin is not that of its URL.
    fn new(mut page: Page, frame: &Value, href: String) -> Option<Self> {
        let origin = Url::parse(&href).ok()?.origin().ascii_serialization();
        let part = |name: &str| Some(frame[name].as_str()?).filter(|part| !part.is_empty());
        let loader = part("loaderId")?.to_owned();
        page.frame = part("id")?.to_owned();
        if frame.get("unreachableUrl").is_some() || frame["securityOrigin"] != origin.as_str() {
            return None;
        }
        Some(Self {
            page,
            loader,
            href,
            origin,
        })
    }

    /// The unique ID of its isolated world.
    async fn world(&mut self) -> Result<String, &'static str> {
        let page = &mut self.page;
        page.command("Runtime.enable", json!({})).await?;
        let world = json!({"frameId": page.frame, "worldName": WORLD});
        let created = page.command("Page.createIsolatedWorld", world).await?;
        // Numeric context IDs can be reused across navigations. Bind the
        // call to this exact world and fail closed on a document switch.
        let mut context = page.world.take().ok_or(FAILED)?;
        if context["id"] != created["executionContextId"] {
            return Err(FAILED);
        }
        let Value::String(unique) = context["uniqueId"].take() else {
            return Err(FAILED);
        };
        // It could have navigated between getFrameTree and creation of the
        // isolated context. Bind both ends of that interval.
        let tree = page.tree().await?;
        let current = find(&tree, &page.frame).ok_or(FAILED)?;
        if current["loaderId"] != self.loader.as_str()
            || current["securityOrigin"] != self.origin.as_str()
        {
            return Err(FAILED);
        }
        Ok(unique)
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
    Argument<bool>,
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

impl<'a> Invocation<'a> {
    /// A call of `form.js` in the `world` of a document with this origin and
    /// URL, which is in a frame or not.
    fn new(
        world: &'a str,
        (origin, href, framed): (&'a str, &'a str, bool),
        reviewed: Option<&'a str>,
        inputs: Option<&'a Value>,
        submit: Option<&'static str>,
    ) -> Self {
        Self {
            unique_context_id: world,
            function_declaration: FORM,
            arguments: Arguments(
                Argument { value: origin },
                Argument { value: href },
                Argument { value: reviewed },
                Argument { value: inputs },
                Argument { value: submit },
                Argument { value: framed },
            ),
            await_promise: true,
            return_by_value: true,
            silent: true,
        }
    }
}

/// A one-operation connection to the page, or to a frame with a process of
/// its own, which has the frames in it that share that one. Discard every
/// unsolicited event except the identity of the isolated world and of frames
/// to connect to; never relay exception details or protocol text.
struct Page {
    socket: WebSocketStream<TcpStream>,
    last: u32,
    /// The frame it is for, and the isolated world there.
    frame: String,
    world: Option<Value>,
    /// Frames in it with a process of their own.
    attached: Vec<String>,
}

impl Page {
    async fn open(port: u16, target: &str) -> Result<Self, &'static str> {
        // Directly address the active page on Chrome's *existing* ephemeral
        // loopback listener. No redirects, name resolution or port forwarding.
        let address = format!("ws://127.0.0.1:{port}/devtools/page/{target}");
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
            .await
            .map_err(|_| FAILED)?;
        let limits = WebSocketConfig::default()
            .max_frame_size(Some(MAX_REPLY))
            .max_message_size(Some(MAX_REPLY));
        let (socket, _) = client_async_with_config(address, stream, Some(limits))
            .await
            .map_err(|_| FAILED)?;
        Ok(Self {
            socket,
            last: 0,
            frame: String::new(),
            world: None,
            attached: Vec::new(),
        })
    }

    /// Has Chrome take connections to `target`, a frame right in this page or
    /// frame with a process of its own.
    async fn attach(&mut self, target: &str) -> Result<(), &'static str> {
        let frames = json!({
            "autoAttach": true, "waitForDebuggerOnStart": false, "flatten": true,
            "filter": [{"type": "iframe"}]
        });
        // Names each before it answers.
        self.command("Target.setAutoAttach", frames).await?;
        self.attached
            .iter()
            .any(|attached| attached == target)
            .then_some(())
            .ok_or(FAILED)
    }

    async fn tree(&mut self) -> Result<Value, &'static str> {
        let mut answer = self.command("Page.getFrameTree", json!({})).await?;
        Ok(answer["frameTree"].take())
    }

    /// What the function returned.
    async fn call(&mut self, call: Invocation<'_>) -> Result<Value, &'static str> {
        let mut answer = self.command("Runtime.callFunctionOn", call).await?;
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
        method: &'static str,
        params: impl Serialize,
    ) -> Result<Value, &'static str> {
        #[derive(Serialize)]
        struct Request<P> {
            id: u32,
            method: &'static str,
            params: P,
        }
        self.last += 1;
        let id = self.last;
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
                if context["name"] == WORLD
                    && context["auxData"]["isDefault"] == false
                    && context["auxData"]["frameId"] == self.frame.as_str()
                {
                    self.world = Some(context.take());
                }
            } else if reply["method"] == "Target.attachedToTarget" {
                let target = &mut reply["params"]["targetInfo"];
                if target["type"] == "iframe"
                    && let Value::String(id) = target["targetId"].take()
                {
                    self.attached.push(id);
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
        for origin in ["http://example.com", "http://192.168.0.10:8080"] {
            let mut plain = valid.clone();
            plain["origin"] = origin.into();
            assert!(accepts(&plain));
        }
        for (key, value) in [
            ("bot_id", json!(0)),
            ("binding", json!("")),
            ("binding", json!("z".repeat(32))),
            ("script", json!("bad")),
            ("origin", json!("https://example.com/")),
            ("origin", json!("https://127.0.0.1")),
            ("origin", json!("https://example.com:443")),
            ("origin", json!("http://example.com:80")),
            ("origin", json!("http://127.0.0.1")),
            ("origin", json!("ftp://example.com")),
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
            target: TOP,
            url: Url::parse("https://example.com/").expect("url"),
        };
        let review = Review::fixture();
        let outcome = active.submit(&review, &request).await;
        let asked = chrome.await.expect("chrome");
        (outcome, asked)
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

    /// A document in a stand-in for Chrome.
    #[derive(Clone)]
    struct Shown {
        id: &'static str,
        /// The frame that has the process it is in.
        process: &'static str,
        parent: Option<&'static str>,
        url: String,
        loader: &'static str,
        /// The role of its only field, or `None` for one that has none.
        role: Option<&'static str>,
    }

    const TOP: &str = "abcdef0123456789abcdef0123456789";
    const TOP_URL: &str = "https://www.example.com/";

    /// The page and frames in it, each as its ID, the process, the parent and
    /// the role of its field. The host is the ID.
    fn shown(
        frames: &[(
            &'static str,
            &'static str,
            &'static str,
            Option<&'static str>,
        )],
    ) -> Vec<Shown> {
        let top = Shown {
            id: TOP,
            process: TOP,
            parent: None,
            url: TOP_URL.into(),
            loader: "document",
            role: None,
        };
        let frames = frames.iter().map(|&(id, process, parent, role)| Shown {
            id,
            process,
            parent: Some(parent),
            url: format!("https://{id}.example/login"),
            loader: "frame-document",
            role,
        });
        std::iter::once(top).chain(frames).collect()
    }

    /// The answer of that Chrome on the connection to `target`, and the
    /// events before it.
    fn answer(shown: &[Shown], target: &str, request: &Value) -> (Vec<Value>, Value) {
        fn tree(shown: &[Shown], target: &str, root: &Shown) -> Value {
            let children: Vec<Value> = shown
                .iter()
                .filter(|child| child.parent == Some(root.id) && child.process == target)
                .map(|child| tree(shown, target, child))
                .collect();
            let (url, fragment) = root.url.split_once('#').unwrap_or((&root.url, ""));
            let origin = Url::parse(url).map(|url| url.origin().ascii_serialization());
            let mut frame = json!({"id": root.id, "loaderId": root.loader, "url": url,
                "securityOrigin": origin.unwrap_or_default()});
            if let Some(parent) = root.parent {
                frame["parentId"] = parent.into();
            }
            if !fragment.is_empty() {
                frame["urlFragment"] = format!("#{fragment}").into();
            }
            json!({"frame": frame, "childFrames": children})
        }
        let process = |id: Option<&str>| {
            let shown = shown.iter().find(|shown| Some(shown.id) == id);
            shown.map(|shown| shown.process)
        };
        let params = &request["params"];
        let world = params["uniqueContextId"].as_str().unwrap_or_default();
        let mut events = Vec::new();
        let result = match request["method"].as_str().unwrap_or_default() {
            "Page.getFrameTree" => {
                let root = shown.iter().find(|shown| shown.id == target);
                json!({"frameTree": root.map(|root| tree(shown, target, root))})
            }
            // The worlds of an earlier connection, in frames too.
            "Runtime.enable" => {
                for (id, shown) in shown.iter().enumerate() {
                    if shown.process == target {
                        events.push(json!({
                            "method": "Runtime.executionContextCreated",
                            "params": {"context": {
                                "id": id, "uniqueId": shown.id, "name": WORLD,
                                "auxData": {"isDefault": false, "frameId": shown.id}
                            }}
                        }));
                    }
                }
                json!({})
            }
            "Page.createIsolatedWorld" => {
                let id = shown.iter().position(|shown| params["frameId"] == shown.id);
                json!({"executionContextId": id})
            }
            "Target.setAutoAttach" => {
                for frame in shown {
                    if frame.process == frame.id && process(frame.parent) == Some(target) {
                        events.push(json!({
                            "method": "Target.attachedToTarget",
                            "params": {"targetInfo": {"targetId": frame.id, "type": "iframe"}}
                        }));
                    }
                }
                json!({})
            }
            "DOM.describeNode" => json!({"node": {"frameId": params["objectId"]}}),
            "Runtime.callFunctionOn" => {
                let children = shown.iter().filter(|child| child.parent == Some(world));
                let arguments = &params["arguments"];
                let shown = shown.iter().find(|shown| shown.id == world);
                let shown = shown.expect("world");
                if params["functionDeclaration"] == ELEMENT {
                    let index = arguments[0]["value"].as_u64().expect("index");
                    let child = children.skip(index as usize).map(|child| child.id).next();
                    json!({"result": {"objectId": child}})
                } else if shown.role == Some("hung") {
                    return (events, Value::Null);
                } else {
                    assert_eq!(arguments[1]["value"], shown.url);
                    assert_eq!(arguments[5]["value"], shown.parent.is_some());
                    let mut field = json!({"target": "@fill:1", "type": "password"});
                    if let Some(role) = shown.role {
                        field["role"] = role.into();
                    }
                    let found = json!({
                        "binding": "b".repeat(32), "signature": "form", "targets": [],
                        "direct": [field], "frames": children.count()
                    });
                    let filled = !arguments[3]["value"].is_null();
                    json!({"result": {"value": if filled { json!(shown.id) } else { found }}})
                }
            }
            method => panic!("{method}"),
        };
        (events, result)
    }

    /// Serves `shown` until dropped with the runtime, and returns its port. A
    /// frame takes connections only once the one around it has attached it.
    async fn chrome(shown: Vec<Shown>) -> u16 {
        use std::sync::{Arc, Mutex};
        use tokio::net::TcpListener;
        use tokio_tungstenite::accept_async;

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("listen");
        let port = listener.local_addr().expect("address").port();
        let attached = Arc::new(Mutex::new(vec![TOP.to_owned()]));
        let shown = Arc::new(shown);
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let (shown, attached) = (shown.clone(), attached.clone());
                tokio::spawn(async move {
                    let mut head = [0; 256];
                    let length = stream.peek(&mut head).await.expect("request");
                    let head = String::from_utf8_lossy(&head[..length]);
                    let path = head.split(' ').nth(1).expect("path");
                    let target = path.rsplit('/').next().expect("target").to_owned();
                    if !attached.lock().expect("attached").contains(&target) {
                        return;
                    }
                    let mut socket = accept_async(stream).await.expect("handshake");
                    while let Some(Ok(Message::Text(text))) = socket.next().await {
                        let request: Value = serde_json::from_str(&text).expect("json");
                        let (events, result) = answer(&shown, &target, &request);
                        for event in events {
                            if let Some(id) = event["params"]["targetInfo"]["targetId"].as_str() {
                                attached.lock().expect("attached").push(id.to_owned());
                            }
                            let event = Message::Text(event.to_string().into());
                            socket.send(event).await.expect("event");
                        }
                        if !result.is_null() {
                            let reply = json!({"id": request["id"], "result": result});
                            let reply = Message::Text(reply.to_string().into());
                            socket.send(reply).await.expect("reply");
                        }
                    }
                });
            }
        });
        port
    }

    /// The header and the review of a page that shows `shown`.
    async fn reviewed(shown: Vec<Shown>) -> (Value, Review) {
        let url = shown[0].url.clone();
        let port = chrome(shown).await;
        let tabs = json!({"tabs": [
            {"active": true, "type": "page", "targetId": TOP, "url": url}
        ]});
        let endpoint = json!({"cdpUrl": format!("ws://127.0.0.1:{port}/devtools/browser/test")});
        let snapshot = json!({"origin": url});
        let (header, review) = review(&snapshot, &tabs, &endpoint, "document")
            .await
            .expect("review");
        let header = header
            .strip_prefix("Croffle-private-form/1 ")
            .expect("header");
        (serde_json::from_str(header).expect("json"), review)
    }

    /// The frame that got the value of a direct fill, on a page that now
    /// shows `shown`.
    async fn filled(
        shown: Vec<Shown>,
        review: &Review,
        origin: &str,
        target: &str,
    ) -> Result<Value, &'static str> {
        let url = Url::parse(&shown[0].url).expect("url");
        let port = chrome(shown).await;
        let inputs = json!([[target, "private"]]);
        let active = Active {
            port,
            target: TOP,
            url,
        };
        let request = Submission {
            bot: 1,
            origin,
            binding: "",
            inputs: &inputs,
            submit: false,
        };
        active.submit(review, &request).await
    }

    #[tokio::test]
    async fn the_only_frame_to_sign_in_takes_the_place_of_the_page() {
        for frames in [
            // In the process of the page, in one of its own, and deeper.
            &[("idp", TOP, TOP, Some("password")), ("ad", TOP, TOP, None)][..],
            &[
                ("ad", "ad", TOP, None),
                ("idp", "idp", TOP, Some("password")),
            ],
            &[
                ("one", TOP, TOP, None),
                ("two", "two", "one", None),
                ("idp", "idp", "two", Some("password")),
            ],
            &[
                ("one", "one", TOP, None),
                ("idp", "one", "one", Some("password")),
            ],
        ] {
            let mut shown = shown(frames);
            // These have no private forms, whatever is in them.
            for url in ["http://idp.example/", "https://127.0.0.1/", "about:blank"] {
                shown.push(Shown {
                    id: "other",
                    process: TOP,
                    parent: Some(TOP),
                    url: url.into(),
                    loader: "other",
                    role: Some("password"),
                });
                let (header, review) = reviewed(shown.clone()).await;
                assert_eq!(
                    header,
                    json!({
                        "origin": "https://idp.example", "binding": "b".repeat(32), "targets": [],
                        "direct": [{"target": "@fill:1", "type": "password", "role": "password"}],
                        "submit": true
                    })
                );
                assert!(review.password("@fill:1"));
                let origin = "https://idp.example";
                let filled = filled(shown.clone(), &review, origin, "@fill:1").await;
                assert_eq!(filled, Ok("idp".into()));
                shown.pop();
            }
        }
    }

    #[tokio::test]
    async fn plain_http_works_too_but_never_stands_in_for_https() {
        let role = Some("password");
        let mut page = shown(&[]);
        page[0].role = role;
        page[0].url = "http://10.0.0.5:8080/login".into();
        let mut framed = shown(&[("idp", TOP, TOP, role)]);
        framed[0].url = "http://www.example.com/".into();
        framed[1].url = "http://idp.example/login".into();
        for (shown, origin, https) in [
            (page, "http://10.0.0.5:8080", "https://10.0.0.5:8080"),
            (framed, "http://idp.example", "https://idp.example"),
        ] {
            let (header, review) = reviewed(shown.clone()).await;
            assert_eq!(header["origin"], origin);
            assert!(review.password("@fill:1"));
            let id = shown.last().expect("document").id;
            let fill = |shown, origin| filled(shown, &review, origin, "@fill:1");
            assert_eq!(fill(shown.clone(), origin).await, Ok(id.into()));
            // Neither a request nor a page of the other scheme.
            assert_eq!(fill(shown.clone(), https).await, Err(FAILED));
            let mut moved = shown;
            for shown in &mut moved {
                shown.url = shown.url.replacen("http:", "https:", 1);
            }
            assert_eq!(fill(moved, origin).await, Err(FAILED));
        }
        // A frame of the other scheme is passed over, whichever is around it.
        for (top, frame) in [("http", "https"), ("https", "http")] {
            let mut mixed = shown(&[("idp", TOP, TOP, role)]);
            mixed[0].url = format!("{top}://www.example.com/");
            mixed[1].url = format!("{frame}://idp.example/login");
            let (header, review) = reviewed(mixed).await;
            assert_eq!(header["origin"], format!("{top}://www.example.com"));
            assert!(review.frame.is_none());
        }
    }

    #[tokio::test]
    async fn the_page_keeps_its_place_unless_one_frame_is_clearly_the_one() {
        let role = Some("password");
        let deep = [
            ("one", TOP, TOP, None),
            ("two", TOP, "one", None),
            ("three", TOP, "two", None),
            ("four", TOP, "three", role),
        ];
        let mut own = shown(&[("idp", TOP, TOP, role)]);
        own[0].role = Some("username");
        let mut many = shown(&[("idp", TOP, TOP, role)]);
        for id in ["a", "b", "c", "d", "e", "f", "g"] {
            many.push(shown(&[(id, TOP, TOP, None)]).remove(1));
        }
        assert_eq!(
            reviewed(many.clone()).await.0["origin"],
            "https://idp.example"
        );
        many.push(shown(&[("h", TOP, TOP, None)]).remove(1));
        for shown in [
            own,
            many,
            shown(&deep),
            shown(&[("a", TOP, TOP, role), ("b", "b", TOP, Some("otp"))]),
            shown(&[("a", TOP, TOP, role), ("b", "b", "a", role)]),
            // It may have one too.
            shown(&[("a", TOP, TOP, role), ("b", TOP, TOP, Some("hung"))]),
        ] {
            let (header, review) = reviewed(shown).await;
            assert_eq!(header["origin"], "https://www.example.com");
            assert!(review.frame.is_none());
        }
    }

    #[tokio::test]
    async fn a_frame_that_changed_since_the_review_gets_nothing() {
        let shown = shown(&[
            ("one", "one", TOP, None),
            ("idp", "idp", "one", Some("password")),
        ]);
        let (_, review) = reviewed(shown.clone()).await;
        let origin = "https://idp.example";
        let fill = |shown: Vec<Shown>| filled(shown, &review, origin, "@fill:1");
        assert_eq!(fill(shown.clone()).await, Ok("idp".into()));
        for change in [
            (|shown| shown[0].loader = "next") as fn(&mut Vec<Shown>),
            |shown| shown[2].loader = "next",
            |shown| shown[2].url.push_str("?next"),
            |shown| shown[2].url.push_str("#next"),
            |shown| shown[2].url = "https://other.example/login".into(),
            |shown| shown[2].parent = Some("elsewhere"),
            |shown| {
                shown.pop();
            },
        ] {
            let mut changed = shown.clone();
            change(&mut changed);
            assert_eq!(fill(changed).await, Err(FAILED));
        }
        // Nor does the page around it stand in, or a private POST.
        for (origin, target) in [("https://www.example.com", "@fill:1"), (origin, "account")] {
            let filled = filled(shown.clone(), &review, origin, target).await;
            assert_eq!(filled, Err(FAILED));
        }
    }

    #[test]
    fn a_direct_value_counts_as_filled_even_in_a_mixed_request_to_be_refused() {
        let filled = |inputs: &Value| -> Vec<String> {
            let pairs = Review::filled(inputs);
            pairs
                .map(|(target, value)| format!("{target} {value}"))
                .collect()
        };
        assert!(filled(&json!([["account", "@fill:1"]])).is_empty());
        assert_eq!(
            filled(&json!([["account", "a"], ["@fill:2", "b"]])),
            ["@fill:2 b"]
        );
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
