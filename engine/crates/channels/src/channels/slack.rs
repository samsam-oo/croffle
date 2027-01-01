//! Slack adapter: Socket Mode for intake, the Web API for replies.
//!
//! `apps.connections.open` (app-level token) returns a one-use WebSocket URL
//! that must be a `wss://` URL on a `slack.com` subdomain. Each event
//! envelope is acknowledged only after the sink stored it; envelopes that
//! carry no message for the configured room are acknowledged unread.
//! Replies use `chat.postMessage` and `reactions.add` (bot token) for the
//! configured room only. URLs, tokens, frames, and provider error text are
//! never logged.
//!
//! The `managed` module serves the connections kept in the database with the
//! same Web API calls and Socket Mode session.

mod extended;
mod managed;
pub mod stop;

pub use extended::{platform_execute, platform_read, postable};

pub use managed::{agent, directory, execute, history, listen, validate};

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
use crate::outbound::{self, Ws};
use crate::{Fault, guard};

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

#[cfg(any(test, feature = "testing"))]
tokio::task_local! {
    /// Web API base of a loopback mock; managed connections reach no other
    /// API in tests.
    pub static TEST_API: Url;
}
/// The API of the loopback mock a unit test names.
#[cfg(any(test, feature = "testing"))]
fn mock(idle: Duration) -> Result<Api, Fault> {
    Ok(Api {
        client: outbound::client()?,
        url: TEST_API
            .try_with(Clone::clone)
            .ok()
            .or_else(crate::channels::mocks::Loopback::slack)
            .ok_or(Fault::Unavailable)?,
        idle,
    })
}

pub struct Slack {
    api: Api,
    bot: Zeroizing<String>,
    app: Zeroizing<String>,
    room: String,
}

/// The Web API; callers name the token of each call.
#[derive(Clone)]
struct Api {
    client: reqwest::Client,
    url: Url,
    idle: Duration,
}

/// One open Socket Mode session.
struct Link {
    ws: Ws,
    idle: Duration,
}

/// Reads `CROFFLE_SLACK_TOKEN` (bot), `CROFFLE_SLACK_APP_TOKEN` (app-level,
/// Socket Mode), and `CROFFLE_SLACK_ROOM` (channel ID) through `lookup`.
/// An unset or empty room falls back to `stored`, the saved room. Both
/// tokens unset or empty disables Slack whatever room is saved; a room
/// variable without tokens, or a partial or malformed set, is
/// [`Fault::Invalid`].
pub fn configured(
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
        api: Api::new(client)?,
        bot,
        app,
        room: room.to_owned(),
    }))
}

fn token(value: &str) -> bool {
    (1..=MAX_TOKEN_BYTES).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_graphic())
}

/// Public (`C…`) or private (`G…`) channel ID.
fn channel(value: &str) -> bool {
    object(value, b"CG")
}

/// Slack object ID whose first letter is one of `kinds`.
fn object(value: &str, kinds: &[u8]) -> bool {
    let mut bytes = value.bytes();
    bytes.next().is_some_and(|kind| kinds.contains(&kind))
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

/// Message text as people typed it, [`bounded`].
fn plain(raw: &str) -> Option<String> {
    bounded(&unescape(raw))
}

/// `text` cut to what a message may hold; `None` when blank. Withheld before
/// a cut could hide a credential from later checks.
fn bounded(text: &str) -> Option<String> {
    let mut text = text.replace('\0', "");
    if text.trim().is_empty() {
        return None;
    }
    if text.len() > MAX_CHAT_TEXT_BYTES {
        text = guard::withhold(text);
        text.truncate(text.floor_char_boundary(MAX_CHAT_TEXT_BYTES));
    }
    Some(text)
}

/// `chat.postMessage` body posting `text` literally.
fn say(room: &str, text: &str) -> Result<Value, Fault> {
    if text.trim().is_empty() || text.chars().count() > MAX_SAY_CHARS {
        return Err(Fault::Invalid);
    }
    Ok(json!({
        "channel": room,
        "text": escape(text),
        "mrkdwn": false,
        "unfurl_links": false,
        "unfurl_media": false,
    }))
}

/// `chat.update` body showing `text` in place of the message `ts`.
///
/// An update cannot turn off formatting or link previews as [`say`] does.
/// So the text goes in a rich text block, which Slack does not parse, with
/// `text` as its plain fallback, and text with a URL, which the block would
/// not make a link, is `Invalid`, like text over Slack's limit for updates.
fn update(room: &str, ts: &str, text: &str) -> Result<Value, Fault> {
    let fallback = escape(text);
    if text.trim().is_empty() || text.contains("://") || fallback.chars().count() > MAX_SAY_CHARS {
        return Err(Fault::Invalid);
    }
    Ok(json!({
        "channel": room,
        "ts": ts,
        "text": fallback,
        "parse": "none",
        "blocks": [{
            "type": "rich_text",
            "elements": [{
                "type": "rich_text_section",
                "elements": [{ "type": "text", "text": text }],
            }],
        }],
    }))
}

/// `reactions.add` and `reactions.remove` body.
fn reaction(room: &str, message: &str, emoji: &str) -> Result<Value, Fault> {
    let name = emoji_name(emoji).ok_or(Fault::Invalid)?;
    if !timestamp(message) {
        return Err(Fault::Invalid);
    }
    Ok(json!({ "channel": room, "timestamp": message, "name": name }))
}

/// Checks a Web API reply; provider error text maps to a category only.
fn ok(reply: &Value) -> Result<(), Fault> {
    if reply.get("ok") == Some(&Value::Bool(true)) {
        return Ok(());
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
            | "invalid_types"
            | "restricted_action"
            | "messages_tab_disabled"
            | "not_allowed_token_type"
            | "no_permission"
            | "access_denied"
            | "method_not_supported_for_channel_type"
            | "method_deprecated"
            | "deprecated_endpoint"
            | "unknown_method"
            | "cant_update_message"
            | "cant_delete_message"
            | "edit_window_closed"
            | "is_inactive"
            | "accesslimited"
            | "app_access_restricted"
            | "channel_is_limited_access"
            | "channel_type_not_supported"
            | "ekm_access_denied"
            | "enterprise_is_restricted"
            | "feature_disabled"
            | "message_limit_exceeded"
            | "message_not_owned_by_app"
            | "not_authorized"
            | "restricted_action_non_threadable_channel"
            | "restricted_action_read_only_channel"
            | "restricted_action_thread_locked"
            | "restricted_action_thread_only_channel"
            | "team_access_not_granted",
        ) => Fault::Forbidden,
        Some("ratelimited" | "rate_limited") => Fault::Limited,
        Some(
            "already_reacted"
            | "no_reaction"
            | "message_not_in_streaming_state"
            | "stopped_by_user",
        ) => Fault::Conflict,
        Some(
            "message_not_found"
            | "thread_not_found"
            | "invalid_thread_ts"
            | "cannot_reply_to_message"
            | "invalid_name"
            | "msg_too_long"
            | "no_text"
            | "too_many_reactions"
            | "invalid_arguments"
            | "invalid_cursor"
            | "invalid_blocks"
            | "invalid_blocks_format"
            | "invalid_chunks"
            | "invalid_ts_latest"
            | "invalid_ts_oldest"
            | "missing_argument"
            | "missing_recipient_team_id"
            | "missing_recipient_user_id"
            | "msg_blocks_too_long"
            | "msg_blocks_too_many"
            | "attachment_payload_limit_exceeded"
            | "too_many_attachments"
            | "too_many_contact_cards"
            | "posting_to_channel_denied"
            | "streaming_mode_mismatch"
            | "thread_ts_not_allowed"
            | "thread_ts_required"
            | "user_not_found",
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
    Some(Incoming {
        id: id.to_owned(),
        text: plain(field("text")?)?,
    })
}

impl Api {
    fn new(client: reqwest::Client) -> Result<Self, Fault> {
        Ok(Self {
            client,
            url: Url::parse(API).map_err(|_| Fault::Invalid)?,
            idle: IDLE,
        })
    }

    /// Calls Web API method `name` once and returns its successful reply.
    async fn call(&self, token: &str, name: &str, body: Option<&Value>) -> Result<Value, Fault> {
        let reply = self.post(token, name, body).await?;
        ok(&reply)?;
        Ok(reply)
    }

    /// Calls Web API method `name` once and returns its reply, which may be
    /// a refusal, see [`ok`].
    async fn post(&self, token: &str, name: &str, body: Option<&Value>) -> Result<Value, Fault> {
        let url = self.url.join(name).map_err(|_| Fault::Invalid)?;
        let mut request = self.client.post(url).bearer_auth(token);
        if let Some(body) = body {
            request = request.json(body);
        }
        outbound::json(request).await
    }

    /// Like [`Api::post`], for the methods that read arguments only from a
    /// form and ignore a JSON body.
    async fn form(&self, token: &str, name: &str, form: &[(&str, &str)]) -> Result<Value, Fault> {
        let url = self.url.join(name).map_err(|_| Fault::Invalid)?;
        outbound::json(self.client.post(url).bearer_auth(token).form(form)).await
    }

    /// Asks for a one-use socket URL with the app-level token.
    async fn ticket(&self, app: &str) -> Result<Zeroizing<String>, Fault> {
        let reply = self.call(app, "apps.connections.open", None).await?;
        let url = reply
            .get("url")
            .and_then(Value::as_str)
            .ok_or(Fault::Unavailable)?;
        self.socket_url(url).map(Zeroizing::new)
    }

    async fn open(&self, app: &str) -> Result<Link, Fault> {
        let url = self.ticket(app).await?;
        Ok(Link {
            ws: outbound::connect(&url).await?,
            idle: self.idle,
        })
    }

    /// Accepts only the provider's WebSocket hosts: `wss` on a `slack.com`
    /// subdomain, default port, no credentials. Mock APIs (tests) may only
    /// point back at their own loopback host and port.
    fn socket_url(&self, raw: &str) -> Result<String, Fault> {
        let url = Url::parse(raw).map_err(|_| Fault::Unavailable)?;
        let trusted = if self.url.scheme() == "https" {
            url.scheme() == "wss"
                && url.port().is_none()
                && matches!(url.host(), Some(Host::Domain(host))
                    if host.strip_suffix(SOCKET_DOMAIN).is_some_and(|sub| !sub.is_empty()))
        } else {
            url.scheme() == "ws" && url.host() == self.url.host() && url.port() == self.url.port()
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
}

impl Link {
    /// Waits for the frame that starts every session.
    async fn hello(&mut self) -> Result<(), Fault> {
        match self.frame(false).await?.get("type").and_then(Value::as_str) {
            Some("hello") => Ok(()),
            _ => Err(Fault::Unavailable),
        }
    }

    /// The next envelope to [`Link::ack`], or `None` when Slack asks to
    /// reconnect.
    async fn next(&mut self) -> Result<Option<Value>, Fault> {
        loop {
            let envelope = self.frame(true).await?;
            let field = |name: &str| envelope.get(name).and_then(Value::as_str);
            if field("type") == Some("disconnect") {
                return match field("reason") {
                    Some("refresh_requested" | "warning") => Ok(None),
                    _ => Err(Fault::Unavailable),
                };
            }
            match field("envelope_id") {
                None => {}
                Some(id) if id.is_empty() || id.len() > MAX_ENVELOPE_ID_BYTES => {
                    return Err(Fault::Unavailable);
                }
                Some(_) => return Ok(Some(envelope)),
            }
        }
    }

    async fn ack(&mut self, envelope: &Value) -> Result<(), Fault> {
        let ack = json!({ "envelope_id": envelope.get("envelope_id") }).to_string();
        self.write(Message::Text(ack.into())).await
    }

    /// The next JSON frame. With `probe`, a silent period pings once before
    /// giving up.
    async fn frame(&mut self, probe: bool) -> Result<Value, Fault> {
        let mut probing = false;
        loop {
            let frame = match timeout(self.idle, self.ws.next()).await {
                Err(_) if probe && !probing => {
                    probing = true;
                    self.write(Message::Ping(Default::default())).await?;
                    continue;
                }
                Ok(Some(Ok(frame))) => frame,
                Err(_) | Ok(None | Some(Err(_))) => return Err(Fault::Unavailable),
            };
            probing = false;
            match frame {
                Message::Text(text) => {
                    return serde_json::from_str(&text).map_err(|_| Fault::Unavailable);
                }
                Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => {}
                Message::Binary(_) | Message::Close(_) => return Err(Fault::Unavailable),
            }
        }
    }

    async fn write(&mut self, message: Message) -> Result<(), Fault> {
        match timeout(WRITE, self.ws.send(message)).await {
            Ok(Ok(())) => Ok(()),
            Err(_) | Ok(Err(_)) => Err(Fault::Unavailable),
        }
    }

    /// Best effort: the session result stands whether or not the peer takes
    /// the close frame.
    async fn close(mut self) {
        let _ = timeout(WRITE, self.ws.close(None)).await;
    }
}

impl Slack {
    /// One connected session: returns `Ok` when Slack asks to reconnect.
    async fn session(&self, link: &mut Link, sink: &dyn Sink) -> Result<(), Fault> {
        link.hello().await?;
        while let Some(envelope) = link.next().await? {
            let room = sink.room(&self.room).await?;
            if let Some(message) = room.as_deref().and_then(|room| {
                envelope
                    .get("payload")
                    .and_then(|payload| incoming(payload, room))
            }) {
                sink.accept_in(room.as_deref(), Some(message), None).await?;
            }
            link.ack(&envelope).await?;
        }
        Ok(())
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

    fn relink(&self, room: &str) -> Result<Arc<dyn Adapter>, Fault> {
        if !channel(room) {
            return Err(Fault::Invalid);
        }
        Ok(Arc::new(Self {
            api: self.api.clone(),
            bot: self.bot.clone(),
            app: self.app.clone(),
            room: room.to_owned(),
        }))
    }
    async fn receive(&self, sink: &dyn Sink) -> Result<(), Fault> {
        let mut link = self.api.open(&self.app).await?;
        let result = self.session(&mut link, sink).await;
        link.close().await;
        result
    }

    async fn send(&self, command: Command<'_>) -> Result<(), Fault> {
        let (method, body) = match command {
            Command::Say(text) => ("chat.postMessage", say(&self.room, text)?),
            Command::React { message, emoji } => {
                ("reactions.add", reaction(&self.room, message, emoji)?)
            }
        };
        match self.api.call(&self.bot, method, Some(&body)).await {
            Ok(_) => Ok(()),
            // Reacting twice leaves the reaction in place.
            Err(Fault::Conflict) => Ok(()),
            Err(fault) => Err(fault),
        }
    }
}

#[cfg(test)]
mod tests {
    mod reload;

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

    pub const ROOM: &str = "C0TESTROOM";
    const BOT: &str = "test-bot-credential";
    const APP: &str = "test-app-credential";
    pub const HELLO: &str = r#"{"type":"hello","num_connections":1}"#;
    pub const REFRESH: &str = r#"{"type":"disconnect","reason":"refresh_requested"}"#;

    pub enum Step {
        /// Sends a frame; an envelope also waits for the client's ACK.
        Send(String),
        /// Reads (answering pings) for a while.
        Listen(Duration),
        /// Neither reads nor writes for a while.
        Silent(Duration),
    }

    pub struct Mock {
        /// `connect`, `ack:<envelope>`, and `accept:<ts>:<text>`, in order.
        log: Mutex<Vec<String>>,
        /// Web API calls: method, Authorization header, JSON body.
        calls: Mutex<Vec<(String, String, Value)>>,
        open: Value,
        reply: Value,
        steps: Vec<Step>,
    }

    impl Mock {
        pub fn record(&self, entry: String) {
            self.log.lock().expect("log lock").push(entry);
        }

        pub fn log(&self) -> Vec<String> {
            self.log.lock().expect("log lock").clone()
        }

        pub fn calls(&self) -> Vec<(String, String, Value)> {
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
    pub async fn serve(open: Value, reply: Value, steps: Vec<Step>) -> (Arc<Mock>, Slack) {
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
            api: Api {
                client: outbound::client().expect("client"),
                url: Url::parse(&format!("http://{addr}/api/")).expect("mock API URL"),
                idle: Duration::from_millis(200),
            },
            bot: Zeroizing::new(BOT.into()),
            app: Zeroizing::new(APP.into()),
            room: ROOM.into(),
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

    pub fn opened() -> Value {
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
        assert_eq!(slack.api.url.as_str(), API);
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
            assert!(slack.api.socket_url(good).is_ok(), "{good}");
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
            assert_eq!(slack.api.socket_url(bad), Err(Fault::Unavailable), "{bad}");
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
