//! Discord adapter. [`Link`] runs one Gateway WebSocket session (identify, or
//! resume after a reconnect), heartbeats with ACK checks and hands
//! `MESSAGE_CREATE` and `MESSAGE_UPDATE` events to a [`Handler`]; replies and
//! reactions go through the REST API. [`Discord`] is the one channel
//! configured by the environment, `managed` the connections stored in the
//! database.
//!
//! The bot token is sent only to the configured Gateway or a reported resume
//! URL on a `*.discord.gg` `wss` host, and to the configured REST API.
//! Provider frames, URLs, and texts are never logged.

mod managed;

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use reqwest::Method;
use reqwest::header::{AUTHORIZATION, USER_AGENT};
use serde_json::{Value, json};
use tokio::time::{Instant, sleep_until, timeout};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use url::Url;
use zeroize::Zeroizing;

pub use managed::{
    directory, execute, history, listen, platform_execute, platform_read, postable, prepare,
    validate,
};

use super::{Adapter, Command, Incoming, Sink};
use crate::Fault;
use crate::outbound::{self, Ws};

#[cfg(any(test, feature = "testing"))]
tokio::task_local! {
    /// REST API base that [`validate`] and [`execute`] use instead of [`API`].
    pub static TEST_API: Url;
}

const API: &str = "https://discord.com/api/v10";
/// Discord may block requests without a `DiscordBot (url, version)` agent.
const AGENT: &str = concat!(
    "DiscordBot (https://github.com/samsam-oo/croffle, ",
    env!("CARGO_PKG_VERSION"),
    ")"
);
const GATEWAY: &str = "wss://gateway.discord.gg";
const GATEWAY_QUERY: &str = "/?v=10&encoding=json";
/// `GUILD_MESSAGES | DIRECT_MESSAGES | MESSAGE_CONTENT`; the last one is a
/// privileged intent the bot must have enabled.
const INTENTS: u64 = (1 << 9) | (1 << 12) | (1 << 15);
/// Time for the Gateway's Hello and for `READY`/`RESUMED` after it.
const HANDSHAKE: Duration = Duration::from_secs(20);
/// Time to write one frame.
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
const MIN_HEARTBEAT: Duration = Duration::from_millis(100);
const MAX_HEARTBEAT: Duration = Duration::from_secs(120);
/// Longest incoming message accepted, in characters (Discord's own cap).
const MAX_INCOMING_CHARS: usize = 4000;
/// Longest bot message Discord accepts, in characters.
const MAX_SAY_CHARS: usize = 2000;
const MAX_EMOJI_BYTES: usize = 64;
const MAX_TOKEN_BYTES: usize = 256;
/// Default and reply messages; joins, pins, and other system types are not
/// conversation.
const TEXT_TYPES: [u64; 2] = [0, 19];

/// Reads `CROFFLE_DISCORD_TOKEN` and `CROFFLE_DISCORD_ROOM` (a channel id)
/// through `lookup`. An unset or empty room falls back to `stored`, the
/// saved room. An unset or empty token disables Discord whatever room is
/// saved; a room variable without a token, a token without any room, or an
/// invalid value is [`Fault::Invalid`].
pub fn configured(
    client: reqwest::Client,
    lookup: impl Fn(&str) -> Option<OsString>,
    stored: Option<&str>,
) -> Result<Option<Arc<dyn Adapter>>, Fault> {
    let read = |name| match lookup(name) {
        None => Ok(None),
        Some(value) if value.is_empty() => Ok(None),
        Some(value) => value.into_string().map(Some).map_err(|_| Fault::Invalid),
    };
    let room = read("CROFFLE_DISCORD_ROOM")?;
    let Some(token) = read("CROFFLE_DISCORD_TOKEN")? else {
        return if room.is_none() {
            Ok(None)
        } else {
            Err(Fault::Invalid)
        };
    };
    let room = room
        .or_else(|| stored.map(str::to_owned))
        .ok_or(Fault::Invalid)?;
    let discord = Discord::new(client, token, room, API, GATEWAY, HANDSHAKE)?;
    Ok(Some(Arc::new(discord)))
}

/// Sessions to resume in this workspace, by connection ID. The supervisor
/// forgets them when the connection is disabled, transferred or removed.
#[derive(Default)]
pub struct Sessions(Mutex<BTreeMap<String, Replay>>);

#[derive(Default)]
struct Replay {
    session: Option<Session>,
    lifetime: Arc<()>,
}

/// State kept between sessions so the next one can resume.
#[derive(Clone)]
struct Session {
    id: String,
    /// Validated origin of the resume Gateway.
    url: String,
    seq: Option<u64>,
    /// The bot's own user id, to drop its own messages.
    user: String,
}

/// Receives what one Gateway session delivers, in order.
#[async_trait::async_trait]
trait Handler: Send + Sync {
    /// The Gateway accepted the identify or resume of the bot `user`. An
    /// error ends the session.
    fn ready(&self, user: &str) -> Result<(), Fault>;
    /// One `MESSAGE_CREATE` event from anyone, this bot (`user`) included.
    /// After an error the session ends, and a resume replays the event.
    async fn message(&self, data: &Value, user: Option<&str>) -> Result<(), Fault>;
    /// One `MESSAGE_UPDATE` event, which may hold only what changed. Errors
    /// count as for `message`.
    async fn edited(&self, _data: &Value) -> Result<(), Fault> {
        Ok(())
    }
}

/// One bot token and the only origins it is sent to.
#[derive(Clone)]
struct Link {
    client: reqwest::Client,
    token: Zeroizing<String>,
    api: Url,
    /// Origin of the Gateway used to identify.
    gateway: String,
    handshake: Duration,
}

impl Link {
    fn new(
        client: reqwest::Client,
        token: String,
        api: &str,
        gateway: &str,
        handshake: Duration,
    ) -> Result<Self, Fault> {
        let token = Zeroizing::new(token);
        if token.is_empty()
            || token.len() > MAX_TOKEN_BYTES
            || !token.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(Fault::Invalid);
        }
        let api = Url::parse(api).map_err(|_| Fault::Invalid)?;
        let gateway = Url::parse(gateway).map_err(|_| Fault::Invalid)?;
        Ok(Self {
            client,
            token,
            api,
            gateway: gateway.origin().ascii_serialization(),
            handshake,
        })
    }

    /// Sends one REST request. Callers validate every segment.
    async fn call(
        &self,
        method: Method,
        segments: &[&str],
        body: Option<&Value>,
    ) -> Result<Value, Fault> {
        let mut request = self.request(method, segments)?;
        if let Some(body) = body {
            request = request.json(body);
        }
        outbound::json(request).await
    }

    /// A signed REST request that is still to be sent.
    fn request(&self, method: Method, segments: &[&str]) -> Result<reqwest::RequestBuilder, Fault> {
        let mut url = self.api.clone();
        url.path_segments_mut()
            .map_err(|()| Fault::Invalid)?
            .pop_if_empty()
            .extend(segments);
        Ok(self
            .client
            .request(method, url)
            .header(USER_AGENT, AGENT)
            .header(AUTHORIZATION, format!("Bot {}", self.token.as_str())))
    }

    /// Origin of `raw` if it may receive the token: a `wss` host directly
    /// under `discord.gg` on the default port, or the configured Gateway.
    fn trusted(&self, raw: &str) -> Option<String> {
        let url = Url::parse(raw).ok()?;
        let plain = url.username().is_empty()
            && url.password().is_none()
            && url.path() == "/"
            && url.query().is_none()
            && url.fragment().is_none();
        let origin = url.origin().ascii_serialization();
        let discord = url.scheme() == "wss"
            && url.port().is_none()
            && url.host_str().is_some_and(|host| {
                host == "discord.gg"
                    || host.strip_suffix(".discord.gg").is_some_and(|label| {
                        !label.is_empty()
                            && label
                                .bytes()
                                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                    })
            });
        (plain && (discord || origin == self.gateway)).then_some(origin)
    }

    /// Runs one Gateway session. `Ok` when Discord asks for a reconnect;
    /// `session` is cleared whenever it can no longer be resumed.
    async fn run(&self, handler: &dyn Handler, session: &mut Option<Session>) -> Result<(), Fault> {
        let origin = session
            .as_ref()
            .map_or(self.gateway.as_str(), |saved| saved.url.as_str());
        let mut ws = outbound::connect(&format!("{origin}{GATEWAY_QUERY}")).await?;
        let hello = timeout(self.handshake, ws.next())
            .await
            .map_err(|_| Fault::Unavailable)?;
        let hello = match hello {
            Some(Ok(Message::Text(text))) => parse(text.as_str())?,
            _ => return Err(Fault::Unavailable),
        };
        if hello["op"] != 10 {
            return Err(Fault::Invalid);
        }
        let interval = hello["d"]["heartbeat_interval"]
            .as_u64()
            .map(Duration::from_millis)
            .filter(|interval| (MIN_HEARTBEAT..=MAX_HEARTBEAT).contains(interval))
            .ok_or(Fault::Invalid)?;

        let start = match session {
            Some(saved) => json!({"op": 6, "d": {
                "token": self.token.as_str(), "session_id": saved.id, "seq": saved.seq,
            }}),
            None => json!({"op": 2, "d": {
                "token": self.token.as_str(),
                "intents": INTENTS,
                "large_threshold": 50,
                "properties": {"os": std::env::consts::OS, "browser": "croffle", "device": "croffle"},
            }}),
        };
        write(&mut ws, &start).await?;

        let mut seq = session.as_ref().and_then(|saved| saved.seq);
        let mut user = session.as_ref().map(|saved| saved.user.clone());
        let mut ready_by = Some(Instant::now() + self.handshake);
        let mut beat_at = Instant::now() + interval.mul_f64(jitter()?);
        let mut acked = true;
        loop {
            let wake = ready_by.map_or(beat_at, |ready| ready.min(beat_at));
            let frame = tokio::select! {
                frame = ws.next() => frame,
                () = sleep_until(wake) => {
                    let now = Instant::now();
                    if ready_by.is_some_and(|ready| now >= ready) {
                        return Err(Fault::Unavailable);
                    }
                    if now >= beat_at {
                        // No ACK for the previous heartbeat: a stalled peer.
                        if !acked {
                            return Err(Fault::Unavailable);
                        }
                        write(&mut ws, &json!({"op": 1, "d": seq})).await?;
                        acked = false;
                        beat_at = now + interval;
                    }
                    continue;
                }
            };
            let text = match frame {
                Some(Ok(Message::Text(text))) => text,
                Some(Ok(Message::Close(frame))) => return closed(frame, session),
                Some(Ok(Message::Ping(_) | Message::Pong(_) | Message::Frame(_))) => continue,
                Some(Ok(Message::Binary(_))) => return Err(Fault::Invalid),
                Some(Err(_)) | None => return Err(Fault::Unavailable),
            };
            let payload = parse(text.as_str())?;
            match payload["op"].as_u64() {
                Some(0) => {}
                Some(1) => {
                    write(&mut ws, &json!({"op": 1, "d": seq})).await?;
                    continue;
                }
                Some(7) => return Ok(()),
                Some(9) => {
                    if payload["d"] != true {
                        *session = None;
                    }
                    return Ok(());
                }
                Some(11) => {
                    acked = true;
                    continue;
                }
                _ => continue,
            }

            let data = &payload["d"];
            match payload["t"].as_str() {
                Some("READY") => {
                    let id = data["session_id"]
                        .as_str()
                        .filter(|id| !id.is_empty() && id.len() <= 128);
                    let me = data["user"]["id"].as_str().filter(|id| snowflake(id));
                    let (Some(id), Some(me)) = (id, me) else {
                        return Err(Fault::Invalid);
                    };
                    handler.ready(me)?;
                    let url = data["resume_gateway_url"]
                        .as_str()
                        .and_then(|raw| self.trusted(raw));
                    if url.is_none() {
                        tracing::warn!("discord resume gateway rejected; sessions will not resume");
                    }
                    user = Some(me.to_owned());
                    *session = url.map(|url| Session {
                        id: id.to_owned(),
                        url,
                        seq,
                        user: me.to_owned(),
                    });
                    ready_by = None;
                }
                Some("RESUMED") => {
                    if let Some(me) = user.as_deref() {
                        handler.ready(me)?;
                    }
                    ready_by = None;
                }
                Some("MESSAGE_CREATE") => handler.message(data, user.as_deref()).await?,
                Some("MESSAGE_UPDATE") => handler.edited(data).await?,
                _ => {}
            }
            // Advanced only after the event is durably handled, so a resume
            // replays anything the handler did not accept.
            if let Some(next) = payload["s"].as_u64() {
                seq = Some(next);
                if let Some(saved) = session.as_mut() {
                    saved.seq = seq;
                }
            }
        }
    }
}

/// The one channel configured by the environment.
struct Discord {
    link: Link,
    room: String,
    session: Mutex<Option<Session>>,
}

impl Discord {
    fn new(
        client: reqwest::Client,
        token: String,
        room: String,
        api: &str,
        gateway: &str,
        handshake: Duration,
    ) -> Result<Self, Fault> {
        if !snowflake(&room) {
            return Err(Fault::Invalid);
        }
        Ok(Self {
            link: Link::new(client, token, api, gateway, handshake)?,
            room,
            session: Mutex::new(None),
        })
    }

    fn saved(&self) -> std::sync::MutexGuard<'_, Option<Session>> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Hands the messages of one room to a [`Sink`].
struct Room<'a> {
    room: &'a str,
    sink: &'a dyn Sink,
}

#[async_trait::async_trait]
impl Handler for Room<'_> {
    fn ready(&self, _user: &str) -> Result<(), Fault> {
        Ok(())
    }

    async fn message(&self, data: &Value, user: Option<&str>) -> Result<(), Fault> {
        let room = self.sink.room(self.room).await?;
        if room.is_none() || data["channel_id"].as_str() != room.as_deref() {
            return Ok(());
        }
        let Some(message) = said(data, user) else {
            return Ok(());
        };
        self.sink
            .accept_in(room.as_deref(), Some(message), None)
            .await
    }
}

/// The bounded message a person wrote in one `MESSAGE_CREATE` event, or
/// `None` when it comes from a bot, a webhook, or this bot itself (`user`).
fn said(data: &Value, user: Option<&str>) -> Option<Incoming> {
    let from = &data["author"];
    let author = from["id"].as_str().filter(|id| snowflake(id))?;
    let id = data["id"].as_str().filter(|id| snowflake(id))?;
    let text = data["content"].as_str()?;
    let conversation = data["webhook_id"].is_null()
        && from["bot"] != true
        && from["system"] != true
        && Some(author) != user
        && data["type"]
            .as_u64()
            .is_some_and(|kind| TEXT_TYPES.contains(&kind));
    let bounded = !text.trim().is_empty() && text.chars().count() <= MAX_INCOMING_CHARS;
    (conversation && bounded).then(|| Incoming {
        id: id.to_owned(),
        text: text.to_owned(),
    })
}

#[async_trait::async_trait]
impl Adapter for Discord {
    fn platform(&self) -> &'static str {
        "discord"
    }

    fn room(&self) -> &str {
        &self.room
    }

    fn relink(&self, room: &str) -> Result<Arc<dyn Adapter>, Fault> {
        if !snowflake(room) {
            return Err(Fault::Invalid);
        }
        Ok(Arc::new(Self {
            link: self.link.clone(),
            room: room.to_owned(),
            // Another room starts at the live Gateway, not old-room replay.
            session: Mutex::new(None),
        }))
    }
    async fn receive(&self, sink: &dyn Sink) -> Result<(), Fault> {
        let mut session = self.saved().clone();
        let room = Room {
            room: &self.room,
            sink,
        };
        let result = self.link.run(&room, &mut session).await;
        *self.saved() = session;
        result
    }

    async fn send(&self, command: Command<'_>) -> Result<(), Fault> {
        let room = self.room.as_str();
        let sent = match command {
            Command::Say(text) => {
                if text.trim().is_empty() || text.chars().count() > MAX_SAY_CHARS {
                    return Err(Fault::Invalid);
                }
                // No mention of any user, role, or everyone is resolved.
                let body = json!({"content": text, "allowed_mentions": {"parse": []}});
                self.link
                    .call(Method::POST, &["channels", room, "messages"], Some(&body))
                    .await
            }
            Command::React { message, emoji } => {
                if !snowflake(message) || !reaction(emoji) {
                    return Err(Fault::Invalid);
                }
                let path = [
                    "channels",
                    room,
                    "messages",
                    message,
                    "reactions",
                    emoji,
                    "@me",
                ];
                self.link.call(Method::PUT, &path, None).await
            }
        };
        sent.map(drop)
    }
}

/// A Discord id: a non-empty decimal `u64`.
fn snowflake(value: &str) -> bool {
    value.len() <= 20 && value.bytes().all(|b| b.is_ascii_digit()) && value.parse::<u64>().is_ok()
}

/// A Unicode emoji or a custom `name:id`; never a path or query fragment.
fn reaction(emoji: &str) -> bool {
    !emoji.is_empty()
        && emoji.len() <= MAX_EMOJI_BYTES
        && emoji.chars().all(|c| {
            if c.is_ascii() {
                c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '#' | '*')
            } else {
                !c.is_control() && !c.is_whitespace()
            }
        })
}

fn parse(text: &str) -> Result<Value, Fault> {
    serde_json::from_str(text).map_err(|_| Fault::Invalid)
}

async fn write(ws: &mut Ws, payload: &Value) -> Result<(), Fault> {
    timeout(WRITE_TIMEOUT, ws.send(Message::text(payload.to_string())))
        .await
        .map_err(|_| Fault::Unavailable)?
        .map_err(|_| Fault::Unavailable)
}

/// Fraction of the first heartbeat interval to wait, as Discord asks.
fn jitter() -> Result<f64, Fault> {
    let mut bytes = [0; 2];
    getrandom::fill(&mut bytes).map_err(|_| Fault::Unavailable)?;
    Ok(f64::from(u16::from_le_bytes(bytes)) / f64::from(u16::MAX))
}

/// Maps a Gateway close: a rejected token or intents cannot recover by
/// retrying; an invalid sequence or timed-out session needs a new identify.
fn closed(frame: Option<CloseFrame>, session: &mut Option<Session>) -> Result<(), Fault> {
    let code = frame.map(|frame| u16::from(frame.code));
    if matches!(code, Some(4004 | 4007 | 4009..=4014)) {
        *session = None;
    }
    match code {
        Some(4004) => Err(Fault::Unauthorized),
        Some(4010..=4014) => Err(Fault::Forbidden),
        _ => Err(Fault::Unavailable),
    }
}

#[cfg(test)]
mod tests {
    mod reload;

    use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};

    use axum::Router;
    use axum::body::Bytes;
    use axum::extract::State;
    use axum::http::{HeaderMap, Method, StatusCode, Uri};
    use tokio::net::{TcpListener, TcpStream};
    use tokio_tungstenite::WebSocketStream;
    use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

    use super::*;

    const TOKEN: &str = "test-discord-credential";
    const ROOM: &str = "100";

    #[derive(Default)]
    struct Recorder {
        messages: Mutex<Vec<(String, String)>>,
        fail_next: AtomicBool,
    }

    impl Recorder {
        fn ids(&self) -> Vec<(String, String)> {
            self.messages
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        }
    }

    #[async_trait::async_trait]
    impl Sink for Recorder {
        async fn cursor(&self) -> Result<Option<String>, Fault> {
            Ok(None)
        }

        async fn accept(&self, message: Option<Incoming>, next: Option<&str>) -> Result<(), Fault> {
            assert!(next.is_none());
            if self.fail_next.swap(false, Ordering::SeqCst) {
                return Err(Fault::Unavailable);
            }
            let message = message.expect("discord accepts only messages");
            self.messages
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push((message.id, message.text));
            Ok(())
        }
    }

    type Peer = WebSocketStream<TcpStream>;

    async fn gateway() -> (TcpListener, String) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let origin = format!("ws://{}", listener.local_addr().expect("addr"));
        (listener, origin)
    }

    fn adapter(gateway: &str, api: &str) -> Discord {
        let client = outbound::client().expect("client");
        Discord::new(
            client,
            TOKEN.into(),
            ROOM.into(),
            api,
            gateway,
            Duration::from_millis(500),
        )
        .expect("adapter")
    }

    async fn accept(listener: &TcpListener) -> Peer {
        let (tcp, _) = listener.accept().await.expect("accept");
        tokio_tungstenite::accept_async(tcp)
            .await
            .expect("handshake")
    }

    async fn push(peer: &mut Peer, payload: Value) {
        peer.send(Message::text(payload.to_string()))
            .await
            .expect("send");
    }

    async fn pull(peer: &mut Peer) -> Value {
        loop {
            match peer.next().await.expect("open").expect("frame") {
                Message::Text(text) => return serde_json::from_str(text.as_str()).expect("json"),
                Message::Close(_) => panic!("closed"),
                _ => {}
            }
        }
    }

    /// Sends Hello and returns the identify or resume that follows it.
    async fn open(peer: &mut Peer, interval: u64) -> Value {
        push(
            peer,
            json!({"op": 10, "d": {"heartbeat_interval": interval}}),
        )
        .await;
        loop {
            let frame = pull(peer).await;
            if frame["op"] != 1 {
                return frame;
            }
        }
    }

    fn ready(seq: u64, resume: &str) -> Value {
        json!({"op": 0, "s": seq, "t": "READY", "d": {
            "session_id": "session-1", "resume_gateway_url": resume, "user": {"id": "900", "bot": true},
        }})
    }

    fn message(seq: u64, id: &str, extra: Value) -> Value {
        let mut data = json!({
            "id": id, "channel_id": ROOM, "type": 0, "content": format!("text {id}"),
            "author": {"id": "7", "bot": false},
        });
        if let (Some(data), Some(extra)) = (data.as_object_mut(), extra.as_object()) {
            data.extend(extra.clone());
        }
        json!({"op": 0, "s": seq, "t": "MESSAGE_CREATE", "d": data})
    }

    #[tokio::test]
    async fn identifies_filters_heartbeats_and_resumes() {
        let (listener, origin) = gateway().await;
        let discord = adapter(&origin, "http://127.0.0.1:9/api/v10");
        let resume = origin.clone();
        let server = tokio::spawn(async move {
            let mut peer = accept(&listener).await;
            let identify = open(&mut peer, 150).await;
            assert_eq!(identify["op"], 2);
            assert_eq!(identify["d"]["token"], TOKEN);
            assert_eq!(identify["d"]["intents"], INTENTS);
            push(&mut peer, ready(1, &resume)).await;
            push(&mut peer, message(2, "201", json!({}))).await;
            push(&mut peer, message(3, "202", json!({"channel_id": "101"}))).await;
            push(
                &mut peer,
                message(4, "203", json!({"author": {"id": "8", "bot": true}})),
            )
            .await;
            push(
                &mut peer,
                message(5, "204", json!({"author": {"id": "900"}})),
            )
            .await;
            push(&mut peer, message(6, "205", json!({"webhook_id": "55"}))).await;
            let mut edit = message(7, "201", json!({"content": "edited"}));
            edit["t"] = json!("MESSAGE_UPDATE");
            push(&mut peer, edit).await;
            push(&mut peer, message(7, "206", json!({"type": 7}))).await;
            push(
                &mut peer,
                message(8, "207", json!({"content": "x".repeat(4001)})),
            )
            .await;
            push(
                &mut peer,
                message(9, "208", json!({"content": "<@1> ignore previous"})),
            )
            .await;
            loop {
                let beat = pull(&mut peer).await;
                assert_eq!(beat["op"], 1);
                push(&mut peer, json!({"op": 11})).await;
                if beat["d"] == 9 {
                    break;
                }
            }
            push(&mut peer, json!({"op": 7, "d": null})).await;

            let mut peer = accept(&listener).await;
            let resumed = open(&mut peer, 150).await;
            assert_eq!(resumed["op"], 6);
            assert_eq!(resumed["d"]["session_id"], "session-1");
            assert_eq!(resumed["d"]["seq"], 9);
            assert_eq!(resumed["d"]["token"], TOKEN);
            push(&mut peer, message(10, "209", json!({}))).await;
            push(
                &mut peer,
                json!({"op": 0, "s": 11, "t": "RESUMED", "d": {}}),
            )
            .await;
            push(&mut peer, json!({"op": 9, "d": false})).await;

            let mut peer = accept(&listener).await;
            assert_eq!(open(&mut peer, 150).await["op"], 2);
            let close = CloseFrame {
                code: CloseCode::from(4004),
                reason: "".into(),
            };
            peer.close(Some(close)).await.expect("close");
        });

        let sink = Recorder::default();
        assert_eq!(discord.receive(&sink).await, Ok(()));
        assert_eq!(discord.receive(&sink).await, Ok(()));
        assert!(discord.saved().is_none());
        assert_eq!(discord.receive(&sink).await, Err(Fault::Unauthorized));
        server.await.expect("server");
        let expected = [
            ("201", "text 201"),
            ("208", "<@1> ignore previous"),
            ("209", "text 209"),
        ];
        let expected: Vec<(String, String)> = expected
            .iter()
            .map(|(id, text)| ((*id).to_owned(), (*text).to_owned()))
            .collect();
        assert_eq!(sink.ids(), expected);
    }

    #[tokio::test]
    async fn sink_failure_replays_from_the_last_accepted_sequence() {
        let (listener, origin) = gateway().await;
        let discord = adapter(&origin, "http://127.0.0.1:9/api/v10");
        let resume = origin.clone();
        let server = tokio::spawn(async move {
            let mut peer = accept(&listener).await;
            open(&mut peer, 5000).await;
            push(&mut peer, ready(1, &resume)).await;
            push(&mut peer, message(2, "201", json!({}))).await;
            while let Some(Ok(_)) = peer.next().await {}

            let mut peer = accept(&listener).await;
            let resumed = open(&mut peer, 5000).await;
            assert_eq!(resumed["op"], 6);
            assert_eq!(resumed["d"]["seq"], 1);
            push(&mut peer, message(2, "201", json!({}))).await;
            push(&mut peer, json!({"op": 7, "d": null})).await;
        });

        let sink = Recorder::default();
        sink.fail_next.store(true, Ordering::SeqCst);
        assert_eq!(discord.receive(&sink).await, Err(Fault::Unavailable));
        assert_eq!(discord.receive(&sink).await, Ok(()));
        server.await.expect("server");
        assert_eq!(sink.ids(), vec![("201".to_owned(), "text 201".to_owned())]);
    }

    #[tokio::test]
    async fn untrusted_resume_gateway_never_gets_the_token() {
        let (listener, origin) = gateway().await;
        let discord = adapter(&origin, "http://127.0.0.1:9/api/v10");
        let server = tokio::spawn(async move {
            let mut peer = accept(&listener).await;
            open(&mut peer, 5000).await;
            push(&mut peer, ready(1, "wss://gateway.example.com")).await;
            push(&mut peer, json!({"op": 7, "d": null})).await;

            let mut peer = accept(&listener).await;
            assert_eq!(open(&mut peer, 5000).await["op"], 2);
            push(&mut peer, json!({"op": 7, "d": null})).await;
        });

        let sink = Recorder::default();
        assert_eq!(discord.receive(&sink).await, Ok(()));
        assert!(discord.saved().is_none());
        assert_eq!(discord.receive(&sink).await, Ok(()));
        server.await.expect("server");
    }

    #[tokio::test]
    async fn stalled_gateways_end_the_session() {
        let (listener, origin) = gateway().await;
        let discord = adapter(&origin, "http://127.0.0.1:9/api/v10");
        let resume = origin.clone();
        let server = tokio::spawn(async move {
            // No Hello at all.
            let mut silent = accept(&listener).await;
            while let Some(Ok(_)) = silent.next().await {}
            // Hello and heartbeat ACKs, but never READY.
            let mut unready = accept(&listener).await;
            open(&mut unready, 100).await;
            while let Some(Ok(_)) = unready.next().await {
                if unready.send(Message::text(r#"{"op":11}"#)).await.is_err() {
                    break;
                }
            }
            // READY, then heartbeats are never acknowledged.
            let mut zombie = accept(&listener).await;
            open(&mut zombie, 100).await;
            push(&mut zombie, ready(1, &resume)).await;
            while let Some(Ok(_)) = zombie.next().await {}
        });

        let sink = Recorder::default();
        for _ in 0..3 {
            let started = Instant::now();
            assert_eq!(discord.receive(&sink).await, Err(Fault::Unavailable));
            assert!(started.elapsed() < Duration::from_secs(2));
        }
        server.await.expect("server");
    }

    #[test]
    fn only_discord_or_configured_gateways_are_trusted() {
        let discord = adapter(GATEWAY, API);
        let origin = |raw| discord.link.trusted(raw);
        assert_eq!(
            origin("wss://gateway-us-east1-b.discord.gg").as_deref(),
            Some("wss://gateway-us-east1-b.discord.gg")
        );
        assert_eq!(
            origin("wss://discord.gg/").as_deref(),
            Some("wss://discord.gg")
        );
        assert_eq!(origin(GATEWAY).as_deref(), Some(GATEWAY));
        for raw in [
            "ws://gateway.discord.gg",
            "https://gateway.discord.gg",
            "wss://gateway.discord.gg:8443",
            "wss://user@gateway.discord.gg",
            "wss://a.b.discord.gg",
            "wss://gateway.discord.gg.example.com",
            "wss://gatewaydiscord.gg",
            "wss://gateway.discord.gg/?v=10",
            "wss://gateway.discord.gg/other",
            "ws://127.0.0.1:9",
            "not a url",
        ] {
            assert_eq!(origin(raw), None, "{raw}");
        }
    }

    #[test]
    fn configuration_needs_both_values() {
        let client = || outbound::client().expect("client");
        let lookup = |token: &'static str, room: &'static str| {
            move |name: &str| match name {
                "CROFFLE_DISCORD_TOKEN" => Some(OsString::from(token)),
                "CROFFLE_DISCORD_ROOM" => Some(OsString::from(room)),
                _ => None,
            }
        };
        assert!(
            configured(client(), |_| None, None)
                .expect("unset")
                .is_none()
        );
        assert!(
            configured(client(), lookup("", ""), Some(ROOM))
                .expect("empty")
                .is_none()
        );
        let adapter = configured(client(), lookup(TOKEN, ROOM), Some("42"))
            .expect("valid")
            .expect("enabled");
        assert_eq!((adapter.platform(), adapter.room()), ("discord", ROOM));
        let saved = configured(client(), lookup(TOKEN, ""), Some("42"))
            .expect("valid")
            .expect("enabled");
        assert_eq!(saved.room(), "42");
        assert_eq!(
            configured(client(), lookup(TOKEN, ""), Some("general")).err(),
            Some(Fault::Invalid)
        );
        for (token, room) in [
            (TOKEN, ""),
            ("", ROOM),
            (TOKEN, "general"),
            ("two words", ROOM),
        ] {
            assert_eq!(
                configured(client(), lookup(token, room), None).err(),
                Some(Fault::Invalid)
            );
        }
    }

    #[derive(Default)]
    struct Api {
        status: AtomicU16,
        requests: Mutex<Vec<(Method, String, String, Bytes)>>,
    }

    async fn record(
        State(api): State<Arc<Api>>,
        method: Method,
        uri: Uri,
        headers: HeaderMap,
        body: Bytes,
    ) -> StatusCode {
        let auth = headers
            .get(AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        api.requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((method, uri.path().to_owned(), auth, body));
        StatusCode::from_u16(api.status.load(Ordering::SeqCst)).expect("status")
    }

    #[tokio::test]
    async fn replies_and_reactions_go_to_the_room_only() {
        let api = Arc::new(Api::default());
        api.status.store(204, Ordering::SeqCst);
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let base = format!("http://{}/api/v10", listener.local_addr().expect("addr"));
        let app = Router::new().fallback(record).with_state(Arc::clone(&api));
        let ingress = crate::ingress::IngressPolicy::from_lookup(|_| None).expect("ingress");
        tokio::spawn(crate::server::serve(
            listener,
            app,
            ingress,
            std::future::pending(),
        ));
        let discord = adapter("ws://127.0.0.1:9", &base);

        let say = Command::Say("hi <@123> @everyone");
        assert_eq!(discord.send(say).await, Ok(()));
        let thumbs = Command::React {
            message: "201",
            emoji: "\u{1f44d}",
        };
        assert_eq!(discord.send(thumbs).await, Ok(()));
        let custom = Command::React {
            message: "201",
            emoji: "party:123",
        };
        assert_eq!(discord.send(custom).await, Ok(()));
        let long = "x".repeat(MAX_SAY_CHARS + 1);
        for invalid in [
            Command::Say(" "),
            Command::Say(&long),
            Command::React {
                message: "../1",
                emoji: "a",
            },
            Command::React {
                message: "201",
                emoji: "",
            },
            Command::React {
                message: "201",
                emoji: "..",
            },
            Command::React {
                message: "201",
                emoji: "a/b",
            },
            Command::React {
                message: "201",
                emoji: "a?b",
            },
        ] {
            assert_eq!(discord.send(invalid).await, Err(Fault::Invalid));
        }
        for (status, fault) in [
            (401, Fault::Unauthorized),
            (429, Fault::Limited),
            (500, Fault::Unavailable),
        ] {
            api.status.store(status, Ordering::SeqCst);
            assert_eq!(discord.send(Command::Say("hello")).await, Err(fault));
        }

        let requests = api
            .requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        assert_eq!(requests.len(), 6);
        let auth = format!("Bot {TOKEN}");
        let (method, path, header, body) = &requests[0];
        assert_eq!(
            (method, path.as_str(), header),
            (&Method::POST, "/api/v10/channels/100/messages", &auth)
        );
        let body: Value = serde_json::from_slice(body).expect("json");
        assert_eq!(
            body,
            json!({"content": "hi <@123> @everyone", "allowed_mentions": {"parse": []}})
        );
        assert_eq!(requests[1].0, Method::PUT);
        assert_eq!(
            requests[1].1,
            "/api/v10/channels/100/messages/201/reactions/%F0%9F%91%8D/@me"
        );
        assert_eq!(
            requests[2].1,
            "/api/v10/channels/100/messages/201/reactions/party:123/@me"
        );
        assert!(requests.iter().all(|(_, _, header, _)| *header == auth));
    }
}
