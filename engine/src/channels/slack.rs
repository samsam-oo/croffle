//! Slack adapter: Socket Mode for intake, the Web API for replies.
//!
//! `apps.connections.open` (app-level token) returns a one-use WebSocket URL
//! that must be a `wss://` URL on a `slack.com` subdomain. Each event
//! envelope is acknowledged only after the sink stored it; envelopes that
//! carry no message for the configured room are acknowledged unread.
//! Replies use `chat.postMessage` and `reactions.add` (bot token) for the
//! configured room only. URLs, tokens, frames, and provider error text are
//! never logged.

use std::ffi::OsString;
use std::sync::Arc;
use std::time::Duration;

use croffle_proto::MAX_CHAT_TEXT_BYTES;
use futures_util::{SinkExt as _, StreamExt as _};
use serde_json::{Value, json};
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;
use url::{Host, Url};
use zeroize::Zeroizing;

use super::{Adapter, Command, Incoming, Sink};
use crate::Fault;
use crate::outbound::{self, Ws};

const API: &str = "https://slack.com/api/";
const SOCKET_DOMAIN: &str = ".slack.com";
/// Silence after which the session pings; a second silent period ends it.
/// The `hello` frame must also arrive within this time.
const IDLE: Duration = Duration::from_secs(30);
const WRITE: Duration = Duration::from_secs(10);
/// Slack's recommended upper bound for one message.
const MAX_SAY_CHARS: usize = 4000;
const MAX_TOKEN_BYTES: usize = 256;
const MAX_ENVELOPE_ID_BYTES: usize = 128;

pub struct Slack {
    client: reqwest::Client,
    bot: Zeroizing<String>,
    app: Zeroizing<String>,
    room: String,
    api: Url,
    idle: Duration,
}

/// Reads `CROFFLE_SLACK_TOKEN` (bot), `CROFFLE_SLACK_APP_TOKEN` (app-level,
/// Socket Mode), and `CROFFLE_SLACK_ROOM` (channel ID) through `lookup`.
/// An unset or empty room falls back to `stored`, the saved room. Both
/// tokens unset or empty disables Slack whatever room is saved; a room
/// variable without tokens, or a partial or malformed set, is
/// [`Fault::Invalid`].
pub(super) fn configured(
    client: reqwest::Client,
    lookup: impl Fn(&str) -> Option<OsString>,
    stored: Option<&str>,
) -> Result<Option<Arc<dyn Adapter>>, Fault> {
    Ok(from_lookup(client, lookup, stored)?.map(|slack| Arc::new(slack) as Arc<dyn Adapter>))
}

fn from_lookup(
    client: reqwest::Client,
    lookup: impl Fn(&str) -> Option<OsString>,
    stored: Option<&str>,
) -> Result<Option<Slack>, Fault> {
    let read = |name: &str| match lookup(name) {
        None => Ok(Zeroizing::new(String::new())),
        Some(value) => value
            .into_string()
            .map(Zeroizing::new)
            .map_err(|_| Fault::Invalid),
    };
    let (bot, app, room) = (
        read("CROFFLE_SLACK_TOKEN")?,
        read("CROFFLE_SLACK_APP_TOKEN")?,
        read("CROFFLE_SLACK_ROOM")?,
    );
    if bot.is_empty() && app.is_empty() {
        return if room.is_empty() {
            Ok(None)
        } else {
            Err(Fault::Invalid)
        };
    }
    let room = match room.as_str() {
        "" => stored.unwrap_or_default(),
        room => room,
    };
    if !token(&bot) || !token(&app) || !channel(room) {
        return Err(Fault::Invalid);
    }
    Ok(Some(Slack {
        client,
        bot,
        app,
        room: room.to_owned(),
        api: Url::parse(API).map_err(|_| Fault::Invalid)?,
        idle: IDLE,
    }))
}

fn token(value: &str) -> bool {
    (1..=MAX_TOKEN_BYTES).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_graphic())
}

/// Public (`C…`) or private (`G…`) channel ID.
fn channel(value: &str) -> bool {
    let mut bytes = value.bytes();
    matches!(bytes.next(), Some(b'C' | b'G'))
        && (9..=24).contains(&value.len())
        && bytes.all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

/// Message timestamp, Slack's message ID: `<seconds>.<micros>`.
fn timestamp(value: &str) -> bool {
    value.len() <= 32
        && value.split_once('.').is_some_and(|(secs, frac)| {
            !secs.is_empty()
                && !frac.is_empty()
                && secs.bytes().chain(frac.bytes()).all(|b| b.is_ascii_digit())
        })
}

/// Reaction name, with or without surrounding colons; Slack takes names,
/// not emoji characters.
fn emoji_name(value: &str) -> Option<&str> {
    let name = value
        .strip_prefix(':')
        .and_then(|rest| rest.strip_suffix(':'))
        .unwrap_or(value);
    ((1..=100).contains(&name.len())
        && !name.starts_with(':')
        && name.bytes().all(|b| {
            b.is_ascii_lowercase()
                || b.is_ascii_digit()
                || matches!(b, b'_' | b'+' | b'-' | b'\'' | b':')
        }))
    .then_some(name)
}

/// Makes `text` literal in Slack: no mentions, links, or broadcasts.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// Checks a Web API reply; provider error text maps to a category only.
fn ok(reply: &Value) -> Result<&Value, Fault> {
    if reply.get("ok") == Some(&Value::Bool(true)) {
        return Ok(reply);
    }
    Err(match reply.get("error").and_then(Value::as_str) {
        Some(
            "invalid_auth" | "not_authed" | "token_revoked" | "token_expired" | "account_inactive",
        ) => Fault::Unauthorized,
        Some(
            "channel_not_found"
            | "not_in_channel"
            | "is_archived"
            | "missing_scope"
            | "restricted_action"
            | "not_allowed_token_type",
        ) => Fault::Forbidden,
        Some("ratelimited") => Fault::Limited,
        Some("already_reacted") => Fault::Conflict,
        Some(
            "message_not_found" | "invalid_name" | "msg_too_long" | "no_text"
            | "too_many_reactions",
        ) => Fault::Invalid,
        _ => Fault::Unavailable,
    })
}

/// The message an event envelope carries for `room`, if any: plain user
/// messages only, never edits, joins, bots (including this app), or other
/// rooms.
fn incoming(payload: &Value, room: &str) -> Option<Incoming> {
    let event = payload.get("event")?;
    let field = |name: &str| event.get(name).and_then(Value::as_str);
    if field("type") != Some("message")
        || field("channel") != Some(room)
        || field("user").is_none()
        || event.get("subtype").is_some()
        || event.get("bot_id").is_some()
    {
        return None;
    }
    let id = field("ts").filter(|ts| timestamp(ts))?;
    let mut text = unescape(field("text")?).replace('\0', "");
    if text.trim().is_empty() {
        return None;
    }
    text.truncate(text.floor_char_boundary(MAX_CHAT_TEXT_BYTES));
    Some(Incoming {
        id: id.to_owned(),
        text,
    })
}

impl Slack {
    fn method(&self, name: &str) -> Result<Url, Fault> {
        self.api.join(name).map_err(|_| Fault::Invalid)
    }

    /// Accepts only the provider's WebSocket hosts: `wss` on a `slack.com`
    /// subdomain, default port, no credentials. Mock APIs (tests) may only
    /// point back at their own loopback host and port.
    fn socket_url(&self, raw: &str) -> Result<String, Fault> {
        let url = Url::parse(raw).map_err(|_| Fault::Unavailable)?;
        let trusted = if self.api.scheme() == "https" {
            url.scheme() == "wss"
                && url.port().is_none()
                && matches!(url.host(), Some(Host::Domain(host))
                    if host.strip_suffix(SOCKET_DOMAIN).is_some_and(|sub| !sub.is_empty()))
        } else {
            url.scheme() == "ws" && url.host() == self.api.host() && url.port() == self.api.port()
        };
        if !trusted
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
        {
            return Err(Fault::Unavailable);
        }
        Ok(url.into())
    }

    /// One connected session: returns `Ok` when Slack asks to reconnect.
    async fn session(&self, ws: &mut Ws, sink: &dyn Sink) -> Result<(), Fault> {
        let mut hello = false;
        let mut probing = false;
        loop {
            let frame = match timeout(self.idle, ws.next()).await {
                Err(_) if hello && !probing => {
                    probing = true;
                    write(ws, Message::Ping(Default::default())).await?;
                    continue;
                }
                Ok(Some(Ok(frame))) => frame,
                Err(_) | Ok(None | Some(Err(_))) => return Err(Fault::Unavailable),
            };
            probing = false;
            let text = match frame {
                Message::Text(text) => text,
                Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => continue,
                Message::Binary(_) | Message::Close(_) => return Err(Fault::Unavailable),
            };
            let envelope: Value = serde_json::from_str(&text).map_err(|_| Fault::Unavailable)?;
            match envelope.get("type").and_then(Value::as_str) {
                Some("hello") => hello = true,
                Some("disconnect") => {
                    return match envelope.get("reason").and_then(Value::as_str) {
                        Some("refresh_requested" | "warning") if hello => Ok(()),
                        _ => Err(Fault::Unavailable),
                    };
                }
                _ if !hello => return Err(Fault::Unavailable),
                _ => {
                    let Some(id) = envelope.get("envelope_id").and_then(Value::as_str) else {
                        continue;
                    };
                    if id.is_empty() || id.len() > MAX_ENVELOPE_ID_BYTES {
                        return Err(Fault::Unavailable);
                    }
                    if let Some(message) = envelope
                        .get("payload")
                        .and_then(|payload| incoming(payload, &self.room))
                    {
                        sink.accept(Some(message), None).await?;
                    }
                    let ack = json!({ "envelope_id": id }).to_string();
                    write(ws, Message::Text(ack.into())).await?;
                }
            }
        }
    }
}

async fn write(ws: &mut Ws, message: Message) -> Result<(), Fault> {
    match timeout(WRITE, ws.send(message)).await {
        Ok(Ok(())) => Ok(()),
        Err(_) | Ok(Err(_)) => Err(Fault::Unavailable),
    }
}

#[async_trait::async_trait]
impl Adapter for Slack {
    fn platform(&self) -> &'static str {
        "slack"
    }

    fn room(&self) -> &str {
        &self.room
    }

    async fn receive(&self, sink: &dyn Sink) -> Result<(), Fault> {
        let request = self
            .client
            .post(self.method("apps.connections.open")?)
            .bearer_auth(self.app.as_str());
        let reply = outbound::json(request).await?;
        let url = ok(&reply)?
            .get("url")
            .and_then(Value::as_str)
            .ok_or(Fault::Unavailable)?;
        let url = Zeroizing::new(self.socket_url(url)?);
        let mut ws = outbound::connect(&url).await?;
        let result = self.session(&mut ws, sink).await;
        // Best effort: the session result stands whether or not the peer
        // takes the close frame.
        let _ = timeout(WRITE, ws.close(None)).await;
        result
    }

    async fn send(&self, command: Command<'_>) -> Result<(), Fault> {
        let (method, body) = match command {
            Command::Say(text) => {
                if text.trim().is_empty() || text.chars().count() > MAX_SAY_CHARS {
                    return Err(Fault::Invalid);
                }
                let body = json!({
                    "channel": self.room,
                    "text": escape(text),
                    "mrkdwn": false,
                    "unfurl_links": false,
                    "unfurl_media": false,
                });
                ("chat.postMessage", body)
            }
            Command::React { message, emoji } => {
                let name = emoji_name(emoji).ok_or(Fault::Invalid)?;
                if !timestamp(message) {
                    return Err(Fault::Invalid);
                }
                let body = json!({ "channel": self.room, "timestamp": message, "name": name });
                ("reactions.add", body)
            }
        };
        let request = self
            .client
            .post(self.method(method)?)
            .bearer_auth(self.bot.as_str())
            .json(&body);
        match ok(&outbound::json(request).await?) {
            Ok(_) => Ok(()),
            // Reacting twice leaves the reaction in place.
            Err(Fault::Conflict) => Ok(()),
            Err(fault) => Err(fault),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;
    use std::sync::Mutex;

    use axum::Router;
    use axum::body::Bytes as Body;
    use axum::extract::ws::{Message as Frame, WebSocket, WebSocketUpgrade};
    use axum::extract::{Path, State};
    use axum::http::{HeaderMap, StatusCode, header};
    use axum::response::Response;
    use axum::routing::{get, post};
    use tokio::net::TcpListener;

    use super::*;
    use crate::ingress::IngressPolicy;

    const ROOM: &str = "C0TESTROOM";
    const BOT: &str = "test-bot-credential";
    const APP: &str = "test-app-credential";
    const HELLO: &str = r#"{"type":"hello","num_connections":1}"#;
    const REFRESH: &str = r#"{"type":"disconnect","reason":"refresh_requested"}"#;

    enum Step {
        /// Sends a frame; an envelope also waits for the client's ACK.
        Send(String),
        /// Reads (answering pings) for a while.
        Listen(Duration),
        /// Neither reads nor writes for a while.
        Silent(Duration),
    }

    struct Mock {
        /// `connect`, `ack:<envelope>`, and `accept:<ts>:<text>`, in order.
        log: Mutex<Vec<String>>,
        /// Web API calls: method, Authorization header, JSON body.
        calls: Mutex<Vec<(String, String, Value)>>,
        open: Value,
        reply: Value,
        steps: Vec<Step>,
    }

    impl Mock {
        fn record(&self, entry: String) {
            self.log.lock().expect("log lock").push(entry);
        }

        fn log(&self) -> Vec<String> {
            self.log.lock().expect("log lock").clone()
        }

        fn calls(&self) -> Vec<(String, String, Value)> {
            self.calls.lock().expect("calls lock").clone()
        }
    }

    async fn method(
        State(mock): State<Arc<Mock>>,
        Path(name): Path<String>,
        headers: HeaderMap,
        body: Body,
    ) -> Response {
        let auth = headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let body = serde_json::from_slice(&body).unwrap_or(Value::Null);
        mock.calls
            .lock()
            .expect("calls lock")
            .push((name.clone(), auth, body));
        let reply = if name == "apps.connections.open" {
            &mock.open
        } else {
            &mock.reply
        };
        crate::http::json(StatusCode::OK, reply.to_string())
    }

    async fn link(State(mock): State<Arc<Mock>>, upgrade: WebSocketUpgrade) -> Response {
        upgrade.on_upgrade(move |socket| script(mock, socket))
    }

    async fn script(mock: Arc<Mock>, mut socket: WebSocket) {
        mock.record("connect".into());
        for step in &mock.steps {
            match step {
                Step::Send(frame) => {
                    if socket
                        .send(Frame::Text(frame.clone().into()))
                        .await
                        .is_err()
                    {
                        return;
                    }
                    let envelope: Value = serde_json::from_str(frame).expect("scripted JSON");
                    if envelope.get("envelope_id").is_none() {
                        continue;
                    }
                    loop {
                        match socket.recv().await {
                            Some(Ok(Frame::Text(ack))) => {
                                let ack: Value = serde_json::from_str(&ack).expect("ACK JSON");
                                let id = ack["envelope_id"].as_str().unwrap_or_default();
                                mock.record(format!("ack:{id}"));
                                break;
                            }
                            Some(Ok(_)) => {}
                            Some(Err(_)) | None => return,
                        }
                    }
                }
                Step::Listen(period) => {
                    let _ = timeout(*period, async {
                        while let Some(Ok(_)) = socket.recv().await {}
                    })
                    .await;
                }
                Step::Silent(period) => tokio::time::sleep(*period).await,
            }
        }
        while let Some(Ok(_)) = socket.recv().await {}
    }

    /// Serves the mock Web API under `/api/` and the socket at `/link/`;
    /// `open` gets `{socket}` replaced with the mock's own socket URL.
    async fn serve(open: Value, reply: Value, steps: Vec<Step>) -> (Arc<Mock>, Slack) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind mock");
        let addr: SocketAddr = listener.local_addr().expect("mock address");
        let open = serde_json::from_str(
            &open
                .to_string()
                .replace("{socket}", &format!("ws://{addr}/link/?ticket=fake")),
        )
        .expect("open reply");
        let mock = Arc::new(Mock {
            log: Mutex::default(),
            calls: Mutex::default(),
            open,
            reply,
            steps,
        });
        let app = Router::new()
            .route("/api/{method}", post(method))
            .route("/link/", get(link))
            .with_state(Arc::clone(&mock));
        tokio::spawn(crate::server::serve(
            listener,
            app,
            IngressPolicy::default(),
            std::future::pending(),
        ));
        let slack = Slack {
            client: outbound::client().expect("client"),
            bot: Zeroizing::new(BOT.into()),
            app: Zeroizing::new(APP.into()),
            room: ROOM.into(),
            api: Url::parse(&format!("http://{addr}/api/")).expect("mock API URL"),
            idle: Duration::from_millis(200),
        };
        (mock, slack)
    }

    struct Recorder {
        mock: Arc<Mock>,
        fail: bool,
    }

    #[async_trait::async_trait]
    impl Sink for Recorder {
        async fn cursor(&self) -> Result<Option<String>, Fault> {
            Ok(None)
        }

        async fn accept(&self, message: Option<Incoming>, next: Option<&str>) -> Result<(), Fault> {
            let (Some(message), None) = (message, next) else {
                return Err(Fault::Invalid);
            };
            if self.fail {
                return Err(Fault::Unavailable);
            }
            self.mock
                .record(format!("accept:{}:{}", message.id, message.text));
            Ok(())
        }
    }

    fn opened() -> Value {
        json!({ "ok": true, "url": "{socket}" })
    }

    fn envelope(id: &str, event: Value) -> Step {
        Step::Send(
            json!({
                "type": "events_api",
                "envelope_id": id,
                "payload": { "type": "event_callback", "event": event },
                "accepts_response_payload": false,
            })
            .to_string(),
        )
    }

    fn message(channel: &str, ts: &str, text: &str) -> Value {
        json!({ "type": "message", "channel": channel, "user": "U0TESTUSER", "ts": ts, "text": text })
    }

    async fn receive(mock: &Arc<Mock>, slack: &Slack, fail: bool) -> Result<(), Fault> {
        let sink = Recorder {
            mock: Arc::clone(mock),
            fail,
        };
        timeout(Duration::from_secs(10), slack.receive(&sink))
            .await
            .expect("session ends")
    }

    fn lookup<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| OsString::from(value))
        }
    }

    #[test]
    fn configuration_is_all_or_nothing() {
        let client = || outbound::client().expect("client");
        assert!(
            from_lookup(client(), lookup(&[]), None)
                .expect("unset")
                .is_none()
        );
        let empty = [
            ("CROFFLE_SLACK_TOKEN", ""),
            ("CROFFLE_SLACK_APP_TOKEN", ""),
            ("CROFFLE_SLACK_ROOM", ""),
        ];
        assert!(
            from_lookup(client(), lookup(&empty), Some(ROOM))
                .expect("empty")
                .is_none()
        );
        assert!(matches!(
            from_lookup(client(), lookup(&[("CROFFLE_SLACK_ROOM", ROOM)]), None),
            Err(Fault::Invalid)
        ));
        let full = [
            ("CROFFLE_SLACK_TOKEN", BOT),
            ("CROFFLE_SLACK_APP_TOKEN", APP),
            ("CROFFLE_SLACK_ROOM", ROOM),
        ];
        let slack = from_lookup(client(), lookup(&full), Some("C0STOREDROOM"))
            .expect("valid")
            .expect("enabled");
        assert_eq!((slack.platform(), slack.room()), ("slack", ROOM));
        assert_eq!(slack.api.as_str(), API);
        let saved = from_lookup(client(), lookup(&full[..2]), Some("C0STOREDROOM"))
            .expect("valid")
            .expect("enabled");
        assert_eq!(saved.room(), "C0STOREDROOM");
        assert!(matches!(
            from_lookup(client(), lookup(&full[..2]), Some("D0DIRECTMSG")),
            Err(Fault::Invalid)
        ));
        let rooms = [
            "",
            "C0TESTROOM\n",
            "D0DIRECTMSG",
            "c0lowercase",
            "C0SHORT",
            "https://slack.com/archives/C0TESTROOM",
        ];
        let broken = ["", "two words", "tab\tinside"]
            .into_iter()
            .flat_map(|token| [(0, token), (1, token)])
            .chain(rooms.into_iter().map(|room| (2, room)));
        for (index, value) in broken {
            let mut vars = full;
            vars[index].1 = value;
            assert!(
                matches!(
                    from_lookup(client(), lookup(&vars), None),
                    Err(Fault::Invalid)
                ),
                "{index} {value:?}"
            );
        }
    }

    #[test]
    fn only_slack_socket_hosts_are_trusted() {
        let full = [
            ("CROFFLE_SLACK_TOKEN", BOT),
            ("CROFFLE_SLACK_APP_TOKEN", APP),
            ("CROFFLE_SLACK_ROOM", ROOM),
        ];
        let slack = from_lookup(outbound::client().expect("client"), lookup(&full), None)
            .expect("valid")
            .expect("enabled");
        for good in [
            "wss://wss-primary.slack.com/link/?ticket=fake",
            "wss://wss-backup.slack.com:443/link/?ticket=fake",
        ] {
            assert!(slack.socket_url(good).is_ok(), "{good}");
        }
        for bad in [
            "ws://wss-primary.slack.com/link/",
            "https://wss-primary.slack.com/link/",
            "wss://slack.com/link/",
            "wss://evilslack.com/link/",
            "wss://wss-primary.slack.com.example.org/link/",
            "wss://wss-primary.slack.com:8443/link/",
            "wss://user:pass@wss-primary.slack.com/link/",
            "wss://wss-primary.slack.com/link/#fragment",
            "wss://127.0.0.1/link/",
            "ws://127.0.0.1/link/",
            "not a url",
        ] {
            assert_eq!(slack.socket_url(bad), Err(Fault::Unavailable), "{bad}");
        }
    }

    #[tokio::test]
    async fn stores_room_messages_before_acknowledging_every_envelope() {
        let steps = vec![
            Step::Send(HELLO.into()),
            envelope("e1", message(ROOM, "1700000000.000100", "hi &lt;b&gt; &amp;lt;")),
            envelope("e2", message("C0OTHERROOM", "1700000000.000200", "elsewhere")),
            envelope("e3", json!({ "type": "message", "channel": ROOM, "bot_id": "B0BOT", "user": "U0BOTUSER", "ts": "1700000000.000300", "text": "bot loop" })),
            envelope("e4", json!({ "type": "message", "subtype": "message_changed", "channel": ROOM, "ts": "1700000000.000400" })),
            envelope("e5", message(ROOM, "not-a-ts", "bad id")),
            envelope("e6", message(ROOM, "1700000000.000600", "  ")),
            envelope("e7", json!({ "type": "reaction_added", "user": "U0TESTUSER" })),
            Step::Send(json!({ "type": "slash_commands", "envelope_id": "e8", "payload": { "text": "/say slack hi" } }).to_string()),
            envelope("e9", message(ROOM, "1700000000.000900", "second")),
            Step::Send(REFRESH.into()),
        ];
        let (mock, slack) = serve(opened(), Value::Null, steps).await;
        assert_eq!(receive(&mock, &slack, false).await, Ok(()));
        let expected = [
            "connect",
            "accept:1700000000.000100:hi <b> &lt;",
            "ack:e1",
            "ack:e2",
            "ack:e3",
            "ack:e4",
            "ack:e5",
            "ack:e6",
            "ack:e7",
            "ack:e8",
            "accept:1700000000.000900:second",
            "ack:e9",
        ];
        assert_eq!(mock.log(), expected);
        let calls = mock.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "apps.connections.open");
        assert_eq!(calls[0].1, format!("Bearer {APP}"));
    }

    #[tokio::test]
    async fn unstored_messages_are_not_acknowledged() {
        let steps = vec![
            Step::Send(HELLO.into()),
            envelope("e1", message(ROOM, "1700000000.000100", "hi")),
        ];
        let (mock, slack) = serve(opened(), Value::Null, steps).await;
        assert_eq!(receive(&mock, &slack, true).await, Err(Fault::Unavailable));
        assert_eq!(mock.log(), ["connect"]);
    }

    #[tokio::test]
    async fn untrusted_socket_urls_and_rejected_opens_never_connect() {
        let foreign = json!({ "ok": true, "url": "ws://127.0.0.1:9/link/?ticket=fake" });
        let (mock, slack) = serve(foreign, Value::Null, Vec::new()).await;
        assert_eq!(receive(&mock, &slack, false).await, Err(Fault::Unavailable));
        assert!(mock.log().is_empty());

        let denied = json!({ "ok": false, "error": "invalid_auth" });
        let (mock, slack) = serve(denied, Value::Null, Vec::new()).await;
        assert_eq!(
            receive(&mock, &slack, false).await,
            Err(Fault::Unauthorized)
        );
        assert!(mock.log().is_empty());
    }

    #[tokio::test]
    async fn sessions_end_on_missing_hello_stalls_and_unknown_disconnects() {
        let silent = || Step::Silent(Duration::from_secs(30));
        for steps in [
            vec![silent()],
            vec![envelope("e1", message(ROOM, "1700000000.000100", "early"))],
            vec![Step::Send(HELLO.into()), silent()],
            vec![
                Step::Send(HELLO.into()),
                Step::Send(json!({ "type": "disconnect", "reason": "link_disabled" }).to_string()),
            ],
        ] {
            let (mock, slack) = serve(opened(), Value::Null, steps).await;
            assert_eq!(receive(&mock, &slack, false).await, Err(Fault::Unavailable));
            assert_eq!(mock.log(), ["connect"]);
        }
    }

    #[tokio::test]
    async fn answered_pings_keep_a_quiet_session_open() {
        let steps = vec![
            Step::Send(HELLO.into()),
            Step::Listen(Duration::from_millis(1000)),
            envelope("e1", message(ROOM, "1700000000.000100", "late")),
            Step::Send(REFRESH.into()),
        ];
        let (mock, slack) = serve(opened(), Value::Null, steps).await;
        assert_eq!(receive(&mock, &slack, false).await, Ok(()));
        assert_eq!(
            mock.log(),
            ["connect", "accept:1700000000.000100:late", "ack:e1"]
        );
    }

    #[tokio::test]
    async fn replies_are_literal_and_bound_to_the_room() {
        let (mock, slack) = serve(opened(), json!({ "ok": true }), Vec::new()).await;
        slack
            .send(Command::Say("<!channel> hi & bye"))
            .await
            .expect("say");
        slack
            .send(Command::React {
                message: "1700000000.000100",
                emoji: ":thumbsup:",
            })
            .await
            .expect("react");
        let calls = mock.calls();
        assert_eq!(calls.len(), 2);
        let bearer = format!("Bearer {BOT}");
        assert_eq!(
            calls[0],
            (
                "chat.postMessage".to_owned(),
                bearer.clone(),
                json!({
                    "channel": ROOM,
                    "text": "&lt;!channel&gt; hi &amp; bye",
                    "mrkdwn": false,
                    "unfurl_links": false,
                    "unfurl_media": false,
                })
            )
        );
        assert_eq!(
            calls[1],
            (
                "reactions.add".to_owned(),
                bearer,
                json!({ "channel": ROOM, "timestamp": "1700000000.000100", "name": "thumbsup" })
            )
        );
    }

    #[tokio::test]
    async fn invalid_commands_are_rejected_before_any_request() {
        let (mock, slack) = serve(opened(), json!({ "ok": true }), Vec::new()).await;
        let long = "a".repeat(MAX_SAY_CHARS + 1);
        for command in [
            Command::Say("   "),
            Command::Say(&long),
            Command::React {
                message: "1700000000.000100",
                emoji: "\u{1f44d}",
            },
            Command::React {
                message: "1700000000.000100",
                emoji: "Thumbs Up",
            },
            Command::React {
                message: "../C0OTHERROOM",
                emoji: "thumbsup",
            },
            Command::React {
                message: "1700000000.000100",
                emoji: ":",
            },
        ] {
            assert_eq!(slack.send(command).await, Err(Fault::Invalid));
        }
        assert!(mock.calls().is_empty());
    }

    #[tokio::test]
    async fn provider_rejections_surface_as_categories() {
        for (error, expected) in [
            ("not_in_channel", Err(Fault::Forbidden)),
            ("token_revoked", Err(Fault::Unauthorized)),
            ("ratelimited", Err(Fault::Limited)),
            ("message_not_found", Err(Fault::Invalid)),
            ("already_reacted", Ok(())),
            ("internal_error", Err(Fault::Unavailable)),
        ] {
            let reply = json!({ "ok": false, "error": error });
            let (_mock, slack) = serve(opened(), reply, Vec::new()).await;
            let react = Command::React {
                message: "1700000000.000100",
                emoji: "eyes",
            };
            assert_eq!(slack.send(react).await, expected, "{error}");
        }
    }
}
