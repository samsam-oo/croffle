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

use super::{Browser, FAILED, web_url};

const FORM: &str = include_str!("form.js");
const WORLD: &str = "croffle-private-form";
const MAX_REPLY: usize = 128 * 1024;

/// Validate independently of the engine. Borrow rather than copying the
/// secret-bearing tree into a debuggable action or a CLI command.
pub(super) fn submission(
    args: &Map<String, Value>,
) -> Result<(i64, &str, &str, &Value), &'static str> {
    let bot = args.get("bot_id").and_then(Value::as_i64).ok_or(FAILED)?;
    let origin = args.get("origin").and_then(Value::as_str).ok_or(FAILED)?;
    let binding = args.get("binding").and_then(Value::as_str).ok_or(FAILED)?;
    let inputs = args.get("inputs").ok_or(FAILED)?;
    let pairs = inputs.as_array().ok_or(FAILED)?;
    let url = web_url(origin)?;
    if args.len() != 4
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
            || pairs[..index].iter().any(|other| other[0] == pair[0])
            || value.is_empty()
            || value.contains('\0')
            || bytes > 128 * 1024
        {
            return Err(FAILED);
        }
    }
    Ok((bot, origin, binding, inputs))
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
                    .is_some_and(|target| target.starts_with("@fill:"))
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
        Self {
            binding: "b".repeat(32),
            target: "abcdef0123456789abcdef0123456789".into(),
            loader: "document".into(),
            signature: "form".into(),
            created: Instant::now(),
        }
    }
}

impl Browser {
    pub(super) async fn snapshot(
        &self,
        bot: i64,
        forms: bool,
        review: &mut Option<Review>,
        guarded: Option<bool>,
    ) -> Result<String, &'static str> {
        let mut commands = vec![json!(["snapshot", "-i"])];
        if forms {
            commands.extend([json!(["tab", "list"]), json!(["get", "cdp-url"])]);
        }
        let answers = self.batch(bot, &commands, 1).await?;
        let page = super::guard::snapshot(&answers[0], guarded);
        let nonempty = |value: &Value| value.as_array().is_some_and(|fields| !fields.is_empty());
        // An unsupported page or a missing debugger never prevents an
        // ordinary snapshot. Include only metadata from this very URL.
        if let [snapshot, tabs, endpoint] = answers.as_slice()
            && let Some(active) = Active::from_cli(tabs, endpoint)
            && snapshot["origin"] == active.url.as_str()
            && let Ok(Ok((mut result, loader))) =
                timeout(Duration::from_secs(2), active.invoke(None)).await
            && (nonempty(&result["targets"]) || nonempty(&result["direct"]))
            && let Value::String(signature) = result["signature"].take()
            && let Value::String(binding) = result["binding"].take()
        {
            #[derive(Serialize)]
            struct Header<'a> {
                origin: String,
                binding: &'a str,
                targets: &'a Value,
                #[serde(skip_serializing_if = "Option::is_none")]
                direct: Option<&'a Value>,
            }
            let header = serde_json::to_string(&Header {
                origin: active.url.origin().ascii_serialization(),
                binding: &binding,
                targets: &result["targets"],
                direct: result.get("direct").filter(|fields| nonempty(fields)),
            })
            .map_err(|_| FAILED)?;
            let snapshot = format!("Croffle-private-form/1 {header}\n{page}");
            *review = Some(Review {
                binding,
                target: active.target.to_owned(),
                loader,
                signature,
                created: Instant::now(),
            });
            return Ok(snapshot);
        }
        Ok(page)
    }

    /// Identify the current top-level document without running a script,
    /// including after navigation to a page ineligible for private forms.
    pub(super) async fn active_loader(&self, bot: i64) -> Result<(String, String), &'static str> {
        let answers = self.active_tab(bot).await?;
        let active = Active::from_cli(&answers[0], &answers[1]).ok_or(FAILED)?;
        let (_, _, loader) = active.connect().await?;
        Ok((active.target.to_owned(), loader))
    }

    async fn active_tab(&self, bot: i64) -> Result<Vec<Value>, &'static str> {
        let commands = [json!(["tab", "list"]), json!(["get", "cdp-url"])];
        self.batch(bot, &commands, 2).await
    }

    pub(super) async fn submit(
        &self,
        bot: i64,
        origin: &str,
        inputs: &Value,
        review: Review,
    ) -> Result<(), &'static str> {
        let answers = self.active_tab(bot).await?;
        let active = Active::from_cli(&answers[0], &answers[1]).ok_or(FAILED)?;
        if active.url.origin().ascii_serialization() != origin
            || active.target != review.target
            || active.invoke(Some((&review, inputs))).await?.0 != true
        {
            return Err(FAILED);
        }
        Ok(())
    }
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

    async fn connect(&self) -> Result<(Page, String, String), &'static str> {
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
        submission: Option<(&Review, &Value)>,
    ) -> Result<(Value, String), &'static str> {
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
        let context = page.world.take().ok_or(FAILED)?;
        if context["id"] != created["executionContextId"]
            || context["auxData"]["frameId"] != frame_id
        {
            return Err(FAILED);
        }
        let unique = context["uniqueId"].as_str().ok_or(FAILED)?;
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
        let direct = submission.is_some_and(|(review, inputs)| review.direct(inputs));
        if submission.is_some() && !direct {
            // A worker may claim the client even after a synchronous check
            // of navigator.serviceWorker.controller. Bypass at dispatch too.
            page.command(5, "Network.setBypassServiceWorker", json!({"bypass": true}))
                .await?;
        }
        let call = Invocation {
            unique_context_id: unique,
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
                Argument {
                    value: submission.map(|(_, inputs)| inputs),
                },
            ),
            await_promise: true,
            return_by_value: true,
            silent: true,
        };
        let mut answer = page.command(6, "Runtime.callFunctionOn", call).await?;
        if answer.get("exceptionDetails").is_some() {
            return Err(FAILED);
        }
        let value = answer
            .pointer_mut("/result/value")
            .map(Value::take)
            .ok_or(FAILED)?;
        Ok((value, loader))
    }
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
    fn a_review_cannot_be_replayed_or_consume_a_different_snapshot() {
        let mut slot = Some(Review::fixture());
        assert!(Review::claim(&mut slot, &"a".repeat(32)).is_err());
        let binding = "b".repeat(32);
        assert!(Review::claim(&mut slot, &binding).is_ok());
        assert!(Review::claim(&mut slot, &binding).is_err());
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
