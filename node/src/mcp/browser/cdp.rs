//! The connection for fixed debugger requests to a bot's own Chrome, over the
//! loopback endpoint that agent-browser's Chrome has anyway. [`super::identity`]
//! and [`super::watch`] each keep one connection. Nothing from outside chooses
//! a request, and nothing that Chrome says is logged.

use std::net::Ipv4Addr;

use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use serde_json::Value;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::{Message, Utf8Bytes};
use tokio_tungstenite::{WebSocketStream, client_async};
use url::Url;

/// The browser's debugger address in the answer to `get cdp-url`, only on
/// this machine.
pub(super) fn endpoint(answer: &Value) -> Option<Url> {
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

/// A connection to the whole browser.
pub(super) struct Connection {
    socket: WebSocketStream<TcpStream>,
    sent: u64,
}

impl Connection {
    pub(super) async fn open(endpoint: &Url) -> Option<Self> {
        let address = (Ipv4Addr::LOCALHOST, endpoint.port()?);
        let stream = TcpStream::connect(address).await.ok()?;
        stream.set_nodelay(true).ok()?;
        let (socket, _) = client_async(endpoint.as_str(), stream).await.ok()?;
        Some(Self { socket, sent: 0 })
    }

    /// Returns the request's ID, or `None` when the connection is gone.
    pub(super) async fn send(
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
    pub(super) async fn next(&mut self) -> Option<Value> {
        loop {
            if let Ok(message) = serde_json::from_str(&self.receive().await?) {
                return Some(message);
            }
        }
    }

    /// [`Connection::next`] as it came. Giving up on it loses nothing.
    pub(super) async fn receive(&mut self) -> Option<Utf8Bytes> {
        loop {
            if let Message::Text(text) = self.socket.next().await?.ok()? {
                return Some(text);
            }
        }
    }

    /// The result of one request; `None` also when Chrome refuses it.
    pub(super) async fn call(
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
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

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
}
