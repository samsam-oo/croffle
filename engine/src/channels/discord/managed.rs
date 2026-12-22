//! Discord for the connections kept in the database ([`registry`]), many
//! rooms per bot: [`validate`] names the bot of a token, [`listen`] runs one
//! Gateway session, and [`execute`] sends one operation.
//!
//! A room is always a parent channel, a forum included. Which channel a
//! thread belongs to is asked from the REST API: once per session for
//! incoming messages, and again for every write, so a connection never
//! reaches a thread of a channel it does not name.
//!
//! [`registry`]: crate::channels::registry

use std::collections::{BTreeMap, HashMap};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use reqwest::Method;
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};

use super::{GATEWAY, HANDSHAKE, Handler, Link, MAX_SAY_CHARS, Session, reaction, said, snowflake};
use crate::channels::commands::Operation;
use crate::channels::registry::{Connection, Secrets};
use crate::channels::{policy, runtime};
use crate::http::AppState;
use crate::{Fault, outbound};

/// Time for one lookup while the Gateway session waits for it.
const LOOKUP: Duration = Duration::from_secs(5);
/// Pause before the second and last try of such a lookup.
const RETRY: Duration = Duration::from_millis(500);
/// Channels remembered per session.
const MAX_CHANNELS: usize = 4096;
/// Most messages one text is split into.
const MAX_PIECES: usize = 10;
/// Longest name given to a new thread, in characters; Discord takes 100.
const MAX_TITLE_CHARS: usize = 80;
/// The type of a one-to-one direct message channel.
const DIRECT: u64 = 1;

static CLIENT: LazyLock<Result<reqwest::Client, Fault>> = LazyLock::new(outbound::client);

/// Sessions to resume, by connection ID with its revision; see [`Kept`].
static SESSIONS: Mutex<BTreeMap<String, (i64, Session)>> = Mutex::new(BTreeMap::new());

fn sessions() -> MutexGuard<'static, BTreeMap<String, (i64, Session)>> {
    SESSIONS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn link(s: &Secrets) -> Result<Link, Fault> {
    #[cfg(not(test))]
    let api = super::API.to_owned();
    // Tests reach their own mock or nothing.
    #[cfg(test)]
    let api = super::TEST_API
        .try_with(ToString::to_string)
        .map_err(|_| Fault::Unavailable)?;
    let client = CLIENT.as_ref().map_err(|fault| *fault)?.clone();
    Link::new(client, s.token.clone(), &api, GATEWAY, HANDSHAKE)
}

/// The user ID of the bot `s` signs in. A token Discord refuses, or one of
/// a person, is `Invalid`.
pub(crate) async fn validate(s: &Secrets) -> Result<String, Fault> {
    if !s.app_token.is_empty() {
        return Err(Fault::Invalid);
    }
    let me = link(s)?
        .call(Method::GET, &["users", "@me"], None)
        .await
        .map_err(|fault| match fault {
            Fault::Unauthorized => Fault::Invalid,
            other => other,
        })?;
    me["id"]
        .as_str()
        .filter(|id| snowflake(id) && me["bot"] == true)
        .map(str::to_owned)
        .ok_or(Fault::Invalid)
}

/// Runs one Gateway session of `c`, resuming the previous one if possible.
/// `Ok` when Discord asks for a reconnect.
pub(crate) async fn listen(state: &AppState, c: &Connection, s: &Secrets) -> Result<(), Fault> {
    let link = link(s)?;
    let live = Live {
        state,
        intake: Intake::new(&link, c),
    };
    let mut kept = Kept::take(c);
    link.run(&live, &mut kept.session).await
}

/// The session of `c` while it runs, put back into [`SESSIONS`] when it
/// ends, also by the abort that follows a changed configuration.
struct Kept<'a> {
    c: &'a Connection,
    session: Option<Session>,
}

impl<'a> Kept<'a> {
    /// Takes the session of this revision or the one before. With more
    /// changes in between `c` may have been disabled for a while, and what
    /// was written then must not be replayed.
    fn take(c: &'a Connection) -> Self {
        let session = sessions()
            .remove(&c.id)
            .filter(|(revision, _)| c.revision - revision <= 1)
            .map(|(_, session)| session);
        Self { c, session }
    }
}

impl Drop for Kept<'_> {
    fn drop(&mut self) {
        if let Some(session) = self.session.take() {
            sessions().insert(self.c.id.clone(), (self.c.revision, session));
        }
    }
}

struct Live<'a> {
    state: &'a AppState,
    intake: Intake<'a>,
}

#[async_trait::async_trait]
impl Handler for Live<'_> {
    fn ready(&self, user: &str) -> Result<(), Fault> {
        let c = self.intake.c;
        if user != c.identity {
            return Err(Fault::Forbidden);
        }
        runtime::connected(&c.id);
        Ok(())
    }

    async fn message(&self, data: &Value, _user: Option<&str>) -> Result<(), Fault> {
        match self.intake.incoming(data).await {
            Ok(Some(message)) => runtime::accept(self.state, self.intake.c, message).await,
            Ok(None) => Ok(()),
            // A deleted channel stays unknown, so replaying the event would
            // never end.
            Err(fault) => {
                tracing::warn!(fault = %fault, "discord channel lookup failed; message dropped");
                Ok(())
            }
        }
    }
}

/// Turns the events of one session into messages for the policy.
struct Intake<'a> {
    link: &'a Link,
    c: &'a Connection,
    /// The parent of each thread seen, `None` for other channels. Neither
    /// ever changes.
    parents: Mutex<HashMap<String, Option<String>>>,
}

impl<'a> Intake<'a> {
    fn new(link: &'a Link, c: &'a Connection) -> Self {
        Self {
            link,
            c,
            parents: Mutex::new(HashMap::new()),
        }
    }

    /// The message in `data` if an allowed person wrote it in a named room,
    /// a thread of one, or, with direct messages on, to the bot itself. An
    /// error means the channel could not be looked up.
    async fn incoming(&self, data: &Value) -> Result<Option<policy::Incoming>, Fault> {
        let config = &self.c.config;
        let Some(said) = said(data, Some(&self.c.identity)) else {
            return Ok(None);
        };
        let Some(channel) = data["channel_id"].as_str().filter(|id| snowflake(id)) else {
            return Ok(None);
        };
        let dm = data["guild_id"].is_null();
        let roles: Vec<String> = data["member"]["roles"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|id| snowflake(id))
            .map(str::to_owned)
            .collect();
        // Checked before any lookup, so strangers cannot cause requests.
        let allowed = config.users.iter().any(|user| user == said.author)
            || (!dm && roles.iter().any(|role| config.roles.contains(role)));
        if !allowed || (dm && !config.rules_for(channel).dm) {
            return Ok(None);
        }
        let parent = if dm {
            None
        } else {
            self.parent(channel).await?
        };
        let (room, thread) = match parent {
            Some(parent) => (parent, Some(channel.to_owned())),
            None => (channel.to_owned(), None),
        };
        if !dm && !config.rooms.contains(&room) {
            return Ok(None);
        }

        let me = self.c.identity.as_str();
        let other = |id: &str| id != me && id != said.author;
        let mentions = || {
            data["mentions"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|user| user["id"].as_str())
        };
        let answered = (data["type"] == 19)
            .then(|| data["referenced_message"]["author"]["id"].as_str())
            .flatten();
        let replied = answered == Some(me);
        // A reply pings its author without naming them in the text.
        let named =
            || said.text.contains(&format!("<@{me}>")) || said.text.contains(&format!("<@!{me}>"));
        let mentioned = mentions().any(|id| id == me) && (!replied || named());
        let other_mention = mentions().any(other)
            || answered.is_some_and(other)
            || data["mention_roles"]
                .as_array()
                .is_some_and(|roles| !roles.is_empty());
        Ok(Some(policy::Incoming {
            id: said.id.to_owned(),
            room,
            thread,
            sender: said.author.to_owned(),
            roles,
            text: said.text.to_owned(),
            dm,
            mentioned,
            replied,
            other_mention,
        }))
    }

    /// The parent channel if `channel` is a thread.
    async fn parent(&self, channel: &str) -> Result<Option<String>, Fault> {
        if let Some(known) = self.parents().get(channel) {
            return Ok(known.clone());
        }
        let found = match self.lookup(channel).await {
            Err(Fault::Unavailable | Fault::Limited) => {
                sleep(RETRY).await;
                self.lookup(channel).await
            }
            found => found,
        }?;
        let parent = parent(&found)?.map(str::to_owned);
        let mut parents = self.parents();
        if parents.len() >= MAX_CHANNELS {
            parents.clear();
        }
        parents.insert(channel.to_owned(), parent.clone());
        Ok(parent)
    }

    async fn lookup(&self, channel: &str) -> Result<Value, Fault> {
        timeout(LOOKUP, self.link.channel(channel))
            .await
            .map_err(|_| Fault::Unavailable)?
    }

    fn parents(&self) -> MutexGuard<'_, HashMap<String, Option<String>>> {
        self.parents.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Sends `op` for `c` and answers the ID of the (first) message posted by
/// `send` and `reply`, else a fixed text.
///
/// The room must be one `c` names or, except for `send`, the direct message
/// channel of an allowed user; a thread must belong to the room. Anything
/// else is `Forbidden` and nothing is posted. A `reply` whose thread is its
/// own message starts that thread, or uses it if it exists. For the other
/// operations `thread` is where the message already is.
pub(crate) async fn execute(c: &Connection, s: &Secrets, op: &Operation) -> Result<String, Fault> {
    let link = link(s)?;
    match op.op.as_str() {
        "send" | "reply" => post(&link, c, op).await,
        "react" | "unreact" => {
            if !snowflake(&op.message) || !reaction(&op.emoji) {
                return Err(Fault::Invalid);
            }
            let (method, done) = if op.op == "react" {
                (Method::PUT, "reacted")
            } else {
                (Method::DELETE, "unreacted")
            };
            let place = place(&link, c, op).await?;
            let path = [
                "channels",
                place.channel,
                "messages",
                &op.message,
                "reactions",
                &op.emoji,
                "@me",
            ];
            link.call(method, &path, None).await?;
            Ok(done.to_owned())
        }
        "typing" => {
            let place = place(&link, c, op).await?;
            let path = ["channels", place.channel, "typing"];
            link.call(Method::POST, &path, None).await?;
            Ok("typing".to_owned())
        }
        _ => Err(Fault::Invalid),
    }
}

/// Where an operation takes effect.
struct Place<'a> {
    channel: &'a str,
    /// The operation names the thread of its own message in `channel`, which
    /// may not exist yet.
    fresh: bool,
}

/// The verified channel or thread of `op`.
async fn place<'a>(link: &Link, c: &Connection, op: &'a Operation) -> Result<Place<'a>, Fault> {
    let room = op.channel.as_str();
    if !snowflake(room) || op.thread.as_deref().is_some_and(|id| !snowflake(id)) {
        return Err(Fault::Invalid);
    }
    let at = |channel| Place {
        channel,
        fresh: false,
    };
    let named = c.config.rooms.iter().any(|named| named == room);
    match op.thread.as_deref() {
        None if named => Ok(at(room)),
        None if op.op != "send" && c.config.rules_for(room).dm => {
            let channel = link.channel(room).await?;
            let allowed = channel["type"] == DIRECT
                && channel["recipients"].as_array().is_some_and(|people| {
                    !people.is_empty()
                        && people.iter().all(|person| {
                            person["id"]
                                .as_str()
                                .is_some_and(|id| c.config.users.iter().any(|user| user == id))
                        })
                });
            allowed.then(|| at(room)).ok_or(Fault::Forbidden)
        }
        Some(thread) if named => {
            // A forum post has the ID of its first message, which is in the
            // post; anywhere else that message is in the room.
            if thread == op.message && !forum(&link.channel(room).await?) {
                return Ok(Place {
                    channel: room,
                    fresh: true,
                });
            }
            link.thread(thread, room).await?;
            Ok(at(thread))
        }
        _ => Err(Fault::Forbidden),
    }
}

async fn post(link: &Link, c: &Connection, op: &Operation) -> Result<String, Fault> {
    let pieces = pieces(&op.text)?;
    let reply = op.op == "reply";
    if reply && !snowflake(&op.message) {
        return Err(Fault::Invalid);
    }
    let place = place(link, c, op).await?;
    let mut channel = place.channel;
    if place.fresh {
        link.start(channel, &op.message, &op.text).await?;
        channel = &op.message;
    }
    let mut first = None;
    for piece in pieces {
        // No mention of any user, role, or everyone is resolved.
        let mut body = json!({
            "content": piece,
            "allowed_mentions": {"parse": [], "replied_user": false},
        });
        // A new thread already shows the message it was started from.
        if reply && !place.fresh && first.is_none() {
            body["message_reference"] =
                json!({"message_id": op.message, "fail_if_not_exists": false});
        }
        let path = ["channels", channel, "messages"];
        let sent = link.call(Method::POST, &path, Some(&body)).await?;
        let id = sent["id"]
            .as_str()
            .filter(|id| snowflake(id))
            .ok_or(Fault::Unavailable)?;
        first.get_or_insert_with(|| id.to_owned());
    }
    first.ok_or(Fault::Invalid)
}

impl Link {
    /// Channel `id` as this bot sees it.
    async fn channel(&self, id: &str) -> Result<Value, Fault> {
        let channel = self.call(Method::GET, &["channels", id], None).await?;
        if channel["id"] == id {
            Ok(channel)
        } else {
            Err(Fault::Unavailable)
        }
    }

    /// `Forbidden` unless `id` is a thread of `room`.
    async fn thread(&self, id: &str, room: &str) -> Result<(), Fault> {
        if parent(&self.channel(id).await?)? == Some(room) {
            Ok(())
        } else {
            Err(Fault::Forbidden)
        }
    }

    /// Starts the thread of `message` in `room`, which gets the message's
    /// ID, or finds the one started before.
    async fn start(&self, room: &str, message: &str, text: &str) -> Result<(), Fault> {
        let path = ["channels", room, "messages", message, "threads"];
        let body = json!({"name": title(text)});
        match self.call(Method::POST, &path, Some(&body)).await {
            Ok(made) if made["id"] == message && parent(&made)? == Some(room) => Ok(()),
            Ok(_) => Err(Fault::Unavailable),
            Err(fault) => self.thread(message, room).await.map_err(|_| fault),
        }
    }
}

/// The parent of a thread, `None` for any other channel.
fn parent(channel: &Value) -> Result<Option<&str>, Fault> {
    match channel["type"].as_u64() {
        // Announcement, public, and private threads.
        Some(10..=12) => channel["parent_id"]
            .as_str()
            .filter(|id| snowflake(id))
            .map(Some)
            .ok_or(Fault::Unavailable),
        Some(_) => Ok(None),
        None => Err(Fault::Unavailable),
    }
}

/// A forum or media channel, which holds posts and no messages.
fn forum(channel: &Value) -> bool {
    matches!(channel["type"].as_u64(), Some(15 | 16))
}

/// The start of the first line of `text`, which is not blank.
fn title(text: &str) -> String {
    let line = text.trim().lines().next().unwrap_or_default();
    line.chars().take(MAX_TITLE_CHARS).collect()
}

/// `text` in pieces Discord accepts, cut at a line or word end when one is
/// in the second half of a piece. Blank or too long text is `Invalid`.
fn pieces(text: &str) -> Result<Vec<&str>, Fault> {
    let mut rest = text.trim();
    let mut pieces = Vec::new();
    while !rest.is_empty() {
        if pieces.len() == MAX_PIECES {
            return Err(Fault::Invalid);
        }
        let cut = match rest.char_indices().nth(MAX_SAY_CHARS) {
            None => rest.len(),
            Some((limit, _)) => {
                let late = |at: &usize| *at >= limit / 2;
                let head = &rest[..limit];
                head.rfind('\n')
                    .filter(late)
                    .or_else(|| head.rfind(' ').filter(late))
                    .unwrap_or(limit)
            }
        };
        pieces.push(rest[..cut].trim_end());
        rest = rest[cut..].trim_start();
    }
    if pieces.is_empty() {
        return Err(Fault::Invalid);
    }
    Ok(pieces)
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::Arc;

    use axum::Router;
    use axum::body::Bytes;
    use axum::extract::State;
    use axum::http::{HeaderMap, StatusCode, Uri, header};
    use tokio::net::TcpListener;
    use url::Url;

    use super::*;
    use crate::channels::discord::TEST_API;

    const TOKEN: &str = "test-discord-credential";
    const BOT: &str = "900";
    const ROOM: &str = "100";
    const FORUM: &str = "150";
    const USER: &str = "7";
    const ROLE: &str = "70";

    /// Answers each `METHOD /path` with its statuses and bodies in turn,
    /// the last one for good, and anything else with 404.
    #[derive(Default)]
    struct Mock {
        answers: Mutex<HashMap<String, VecDeque<(u16, Value)>>>,
        calls: Mutex<Vec<(String, Value)>>,
    }

    impl Mock {
        fn answer(&self, call: &str, status: u16, body: Value) {
            let mut answers = self.answers.lock().expect("answers");
            let queue = answers.entry(call.to_owned()).or_default();
            queue.push_back((status, body));
        }

        /// The calls since the last time.
        fn take(&self) -> Vec<(String, Value)> {
            std::mem::take(&mut *self.calls.lock().expect("calls"))
        }

        fn names(&self) -> Vec<String> {
            self.take().into_iter().map(|(call, _)| call).collect()
        }
    }

    async fn reply(
        State(mock): State<Arc<Mock>>,
        method: Method,
        uri: Uri,
        headers: HeaderMap,
        body: Bytes,
    ) -> (StatusCode, String) {
        assert_eq!(headers[header::AUTHORIZATION], format!("Bot {TOKEN}"));
        let agent = headers[header::USER_AGENT].to_str().expect("agent");
        assert!(agent.starts_with("DiscordBot (https://"), "{agent}");
        let call = format!("{method} {}", uri.path());
        let body = serde_json::from_slice(&body).unwrap_or(Value::Null);
        let mut answers = mock.answers.lock().expect("answers");
        let answer = answers.get_mut(&call).and_then(|queue| {
            if queue.len() > 1 {
                queue.pop_front()
            } else {
                queue.front().cloned()
            }
        });
        mock.calls.lock().expect("calls").push((call, body));
        match answer {
            Some((204, _)) => (StatusCode::NO_CONTENT, String::new()),
            Some((status, body)) => {
                let status = StatusCode::from_u16(status).expect("status");
                (status, body.to_string())
            }
            None => (StatusCode::NOT_FOUND, String::new()),
        }
    }

    /// A mock that knows text channels 100 and 101, forum 150, threads 300
    /// (of 100), 301 (of 101) and post 350 (of 150), and the direct message
    /// channels 500 (with user 7) and 501 (with a stranger).
    async fn mock() -> (Arc<Mock>, Url) {
        let mock = Arc::new(Mock::default());
        for (id, kind, parent) in [
            (ROOM, 0, Value::Null),
            ("101", 0, json!("40")),
            (FORUM, 15, Value::Null),
            ("300", 11, json!(ROOM)),
            ("301", 11, json!("101")),
            ("350", 11, json!(FORUM)),
        ] {
            let channel = json!({"id": id, "type": kind, "parent_id": parent});
            mock.answer(&format!("GET /channels/{id}"), 200, channel);
        }
        for (id, user) in [("500", USER), ("501", "8")] {
            let channel = json!({"id": id, "type": 1, "recipients": [{"id": user}]});
            mock.answer(&format!("GET /channels/{id}"), 200, channel);
        }
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let app = Router::new().fallback(reply).with_state(Arc::clone(&mock));
        let ingress = crate::ingress::IngressPolicy::from_lookup(|_| None).expect("ingress");
        tokio::spawn(crate::server::serve(
            listener,
            app,
            ingress,
            std::future::pending(),
        ));
        let api = Url::parse(&format!("http://{addr}")).expect("url");
        (mock, api)
    }

    fn connection() -> Connection {
        let mut config: crate::channels::registry::Config = serde_json::from_value(json!({
            "name": "test", "provider": "discord", "owner": 1, "enabled": true,
            "rooms": [ROOM, FORUM], "users": [USER], "roles": [ROLE],
        }))
        .expect("config");
        config.rules.dm = true;
        Connection {
            id: "0".repeat(32),
            revision: 1,
            sponsor: 1,
            identity: BOT.into(),
            config,
            generation: String::new(),
        }
    }

    fn secrets() -> Secrets {
        Secrets {
            token: TOKEN.into(),
            app_token: String::new(),
        }
    }

    async fn run(api: &Url, op: Value) -> Result<String, Fault> {
        let op: Operation = serde_json::from_value(op).expect("operation");
        TEST_API
            .scope(api.clone(), execute(&connection(), &secrets(), &op))
            .await
    }

    /// A guild message of user 7 in the room, with `extra` fields replaced.
    fn event(extra: Value) -> Value {
        let mut data = json!({
            "id": "200", "channel_id": ROOM, "guild_id": "1", "type": 0, "content": "hello",
            "author": {"id": USER}, "member": {"roles": []}, "mentions": [], "mention_roles": [],
        });
        if let (Some(data), Some(extra)) = (data.as_object_mut(), extra.as_object()) {
            data.extend(extra.clone());
        }
        data
    }

    #[tokio::test]
    async fn only_allowed_people_in_named_rooms_are_heard() {
        let (mock, api) = mock().await;
        let link = TEST_API
            .scope(api, async { link(&secrets()) })
            .await
            .expect("link");
        let mut c = connection();
        let intake = Intake::new(&link, &c);
        let stranger = json!({"id": "8"});
        for ignored in [
            json!({"author": stranger}),
            json!({"author": stranger, "channel_id": "300", "member": {"roles": ["71"]}}),
            // A role means nothing in a direct message.
            json!({"author": stranger, "guild_id": null, "member": {"roles": [ROLE]}}),
            json!({"author": {"id": USER, "bot": true}}),
            json!({"webhook_id": "55"}),
            json!({"content": " "}),
        ] {
            let heard = intake.incoming(&event(ignored.clone())).await;
            assert!(heard.expect("ignored").is_none(), "{ignored}");
        }
        assert!(mock.take().is_empty(), "a stranger caused a lookup");

        let heard = async |extra| intake.incoming(&event(extra)).await.expect("lookup");
        let direct = heard(json!({"channel_id": "500", "guild_id": null}))
            .await
            .expect("direct message");
        assert!(direct.dm);
        assert_eq!((direct.room.as_str(), direct.thread), ("500", None));
        assert!(mock.take().is_empty());

        for _ in 0..2 {
            let threaded = heard(json!({
                "channel_id": "300", "author": stranger, "member": {"roles": [ROLE]},
            }))
            .await
            .expect("thread of the room");
            assert_eq!(threaded.room, ROOM);
            assert_eq!(threaded.thread.as_deref(), Some("300"));
            assert_eq!(
                (threaded.sender.as_str(), threaded.roles),
                ("8", vec![ROLE.to_owned()])
            );
            assert!(!threaded.dm);
            // The category of a channel is not a room.
            assert!(heard(json!({"channel_id": "101"})).await.is_none());
            assert!(heard(json!({"channel_id": "301"})).await.is_none());
        }
        assert_eq!(
            mock.names(),
            [
                "GET /channels/300",
                "GET /channels/101",
                "GET /channels/301"
            ],
            "each channel is looked up once"
        );

        c.config.rules.dm = false;
        let intake = Intake::new(&link, &c);
        let direct = event(json!({"channel_id": "500", "guild_id": null}));
        assert!(intake.incoming(&direct).await.expect("ignored").is_none());
    }

    #[tokio::test]
    async fn a_failed_lookup_is_tried_twice_and_not_remembered() {
        let (mock, api) = mock().await;
        mock.answer("GET /channels/302", 500, Value::Null);
        mock.answer(
            "GET /channels/302",
            200,
            json!({"id": "302", "type": 12, "parent_id": ROOM}),
        );
        let link = TEST_API
            .scope(api, async { link(&secrets()) })
            .await
            .expect("link");
        let c = connection();
        let intake = Intake::new(&link, &c);
        let recovered = intake.incoming(&event(json!({"channel_id": "302"}))).await;
        let recovered = recovered.expect("second try").expect("message");
        assert_eq!(recovered.thread.as_deref(), Some("302"));
        mock.take();

        // Deleted in the meantime.
        let gone = event(json!({"channel_id": "303"}));
        assert_eq!(intake.incoming(&gone).await.err(), Some(Fault::Unavailable));
        assert_eq!(mock.take().len(), 2);
        mock.answer(
            "GET /channels/303",
            200,
            json!({"id": "303", "type": 11, "parent_id": ROOM}),
        );
        assert!(intake.incoming(&gone).await.expect("lookup").is_some());
    }

    #[tokio::test]
    async fn mentions_and_replies_tell_who_is_addressed() {
        let (_mock, api) = mock().await;
        let link = TEST_API
            .scope(api, async { link(&secrets()) })
            .await
            .expect("link");
        let c = connection();
        let intake = Intake::new(&link, &c);
        let bot = json!([{"id": BOT}]);
        let to = |author: &str| json!({"author": {"id": author}});
        for (extra, expected) in [
            (json!({}), (false, false, false)),
            // Typed inside code: Discord resolves no mention.
            (json!({"content": "`<@900>`"}), (false, false, false)),
            (
                json!({"content": "<@900> hi", "mentions": bot}),
                (true, false, false),
            ),
            (
                json!({"content": "<@900> <@8>", "mentions": [{"id": BOT}, {"id": "8"}]}),
                (true, false, true),
            ),
            (json!({"mention_roles": ["70"]}), (false, false, true)),
            // The ping of a reply is not a mention.
            (
                json!({"type": 19, "referenced_message": to(BOT), "mentions": bot}),
                (false, true, false),
            ),
            (
                json!({
                    "type": 19, "referenced_message": to(BOT), "mentions": bot,
                    "content": "<@!900> again",
                }),
                (true, true, false),
            ),
            (
                json!({"type": 19, "referenced_message": to("8")}),
                (false, false, true),
            ),
            (
                json!({"type": 19, "referenced_message": to(USER)}),
                (false, false, false),
            ),
            // The message answered was deleted.
            (
                json!({"type": 19, "referenced_message": null}),
                (false, false, false),
            ),
        ] {
            let m = intake.incoming(&event(extra.clone())).await;
            let m = m.expect("lookup").expect("message");
            assert_eq!(
                (m.mentioned, m.replied, m.other_mention),
                expected,
                "{extra}"
            );
        }
    }

    #[tokio::test]
    async fn only_a_bot_token_names_an_identity() {
        let (mock, api) = mock().await;
        let me = "GET /users/@me";
        mock.answer(me, 200, json!({"id": BOT, "bot": true}));
        mock.answer(me, 200, json!({"id": BOT}));
        mock.answer(me, 200, json!({"id": "../1", "bot": true}));
        mock.answer(me, 401, json!({"message": "401: Unauthorized"}));
        mock.answer(me, 500, Value::Null);
        let check = async |s: Secrets| TEST_API.scope(api.clone(), validate(&s)).await;
        assert_eq!(check(secrets()).await, Ok(BOT.to_owned()));
        for fault in [
            Fault::Invalid,
            Fault::Invalid,
            Fault::Invalid,
            Fault::Unavailable,
        ] {
            assert_eq!(check(secrets()).await, Err(fault));
        }
        mock.take();
        for (token, app_token) in [("", ""), ("two words", ""), (TOKEN, "xapp")] {
            let s = Secrets {
                token: token.into(),
                app_token: app_token.into(),
            };
            assert_eq!(check(s).await, Err(Fault::Invalid));
        }
        assert!(mock.take().is_empty());
    }

    #[tokio::test]
    async fn messages_go_to_verified_places_only() {
        let (mock, api) = mock().await;
        for (channel, id) in [(ROOM, "400"), ("300", "401"), ("500", "402")] {
            let post = format!("POST /channels/{channel}/messages");
            mock.answer(&post, 200, json!({"id": id}));
        }
        let quiet = json!({"parse": [], "replied_user": false});

        let send = json!({"op": "send", "channel": ROOM, "text": "hi @everyone"});
        assert_eq!(run(&api, send).await, Ok("400".to_owned()));
        assert_eq!(
            mock.take(),
            [(
                "POST /channels/100/messages".to_owned(),
                json!({"content": "hi @everyone", "allowed_mentions": quiet})
            )]
        );

        let reply =
            json!({"op": "reply", "channel": ROOM, "thread": "300", "message": "201", "text": "a"});
        assert_eq!(run(&api, reply).await, Ok("401".to_owned()));
        let calls = mock.take();
        assert_eq!(calls[0].0, "GET /channels/300");
        assert_eq!(calls[1].0, "POST /channels/300/messages");
        assert_eq!(
            calls[1].1["message_reference"],
            json!({"message_id": "201", "fail_if_not_exists": false})
        );

        let direct = json!({"op": "reply", "channel": "500", "message": "201", "text": "a"});
        assert_eq!(run(&api, direct).await, Ok("402".to_owned()));
        mock.take();

        for (op, fault) in [
            // Not a named room, a thread of another one, or no thread.
            (json!({"channel": "101"}), Fault::Forbidden),
            (json!({"channel": "300"}), Fault::Forbidden),
            (json!({"channel": ROOM, "thread": "301"}), Fault::Forbidden),
            (json!({"channel": ROOM, "thread": "101"}), Fault::Forbidden),
            (json!({"channel": "101", "thread": "301"}), Fault::Forbidden),
            // The direct message of a stranger, and one with a thread.
            (json!({"channel": "501"}), Fault::Forbidden),
            (json!({"channel": "500", "thread": "300"}), Fault::Forbidden),
            // Direct messages are only answered.
            (json!({"channel": "500", "op": "send"}), Fault::Forbidden),
            (json!({"channel": "../100"}), Fault::Invalid),
            (json!({"channel": ROOM, "thread": "@me"}), Fault::Invalid),
            (json!({"channel": ROOM, "message": "x"}), Fault::Invalid),
            (json!({"channel": ROOM, "text": " "}), Fault::Invalid),
            (json!({"channel": ROOM, "op": "delete"}), Fault::Invalid),
        ] {
            let mut full = json!({"op": "reply", "message": "201", "text": "a"});
            if let (Some(full), Some(op)) = (full.as_object_mut(), op.as_object()) {
                full.extend(op.clone());
            }
            assert_eq!(run(&api, full).await, Err(fault), "{op}");
        }
        let calls = mock.names();
        assert!(calls.iter().all(|call| call.starts_with("GET ")));
    }

    #[tokio::test]
    async fn a_reply_starts_the_thread_of_its_message_once() {
        let (mock, api) = mock().await;
        let start = "POST /channels/100/messages/201/threads";
        let thread = json!({"id": "201", "type": 11, "parent_id": ROOM});
        mock.answer(start, 201, thread.clone());
        mock.answer(start, 400, json!({"code": 160004}));
        mock.answer("POST /channels/201/messages", 200, json!({"id": "400"}));
        let reply = json!({
            "op": "reply", "channel": ROOM, "thread": "201", "message": "201",
            "text": "\nFirst line\nsecond",
        });
        assert_eq!(run(&api, reply.clone()).await, Ok("400".to_owned()));
        let calls = mock.take();
        let names: Vec<_> = calls.iter().map(|(call, _)| call.as_str()).collect();
        assert_eq!(
            names,
            ["GET /channels/100", start, "POST /channels/201/messages"]
        );
        assert_eq!(calls[1].1, json!({"name": "First line"}));
        assert!(calls[2].1["message_reference"].is_null());

        // Refused, and no such thread exists: nothing is posted.
        assert_eq!(run(&api, reply.clone()).await, Err(Fault::Unavailable));
        assert_eq!(
            mock.names(),
            ["GET /channels/100", start, "GET /channels/201"]
        );

        // Refused because it exists already.
        mock.answer("GET /channels/201", 200, thread);
        assert_eq!(run(&api, reply).await, Ok("400".to_owned()));
        mock.take();

        // The first message of a forum post has the ID of the post.
        mock.answer("POST /channels/350/messages", 200, json!({"id": "401"}));
        let post = json!({
            "op": "reply", "channel": FORUM, "thread": "350", "message": "350", "text": "a",
        });
        assert_eq!(run(&api, post).await, Ok("401".to_owned()));
        assert_eq!(
            mock.names(),
            [
                "GET /channels/150",
                "GET /channels/350",
                "POST /channels/350/messages"
            ]
        );
    }

    #[tokio::test]
    async fn status_marks_stay_where_the_message_is() {
        let (mock, api) = mock().await;
        let eyes = "messages/201/reactions/%F0%9F%91%80/@me";
        for call in [
            format!("PUT /channels/100/{eyes}"),
            format!("DELETE /channels/300/{eyes}"),
            "POST /channels/100/typing".to_owned(),
        ] {
            mock.answer(&call, 204, Value::Null);
        }
        // The thread of the message need not exist yet.
        let react = json!({
            "op": "react", "channel": ROOM, "thread": "201", "message": "201", "emoji": "\u{1f440}",
        });
        assert_eq!(run(&api, react).await, Ok("reacted".to_owned()));
        let unreact = json!({
            "op": "unreact", "channel": ROOM, "thread": "300", "message": "201",
            "emoji": "\u{1f440}",
        });
        assert_eq!(run(&api, unreact).await, Ok("unreacted".to_owned()));
        let typing = json!({"op": "typing", "channel": ROOM});
        assert_eq!(run(&api, typing).await, Ok("typing".to_owned()));
        mock.take();

        // Typing shows in the thread or direct message asked in, nowhere else.
        for (target, place) in [
            (json!({"channel": ROOM, "thread": "300"}), "300"),
            (json!({"channel": FORUM, "thread": "350"}), "350"),
            (json!({"channel": "500"}), "500"),
        ] {
            let call = format!("POST /channels/{place}/typing");
            mock.answer(&call, 204, Value::Null);
            let mut typing = target;
            typing["op"] = json!("typing");
            assert_eq!(run(&api, typing).await, Ok("typing".to_owned()));
            assert_eq!(mock.names(), [format!("GET /channels/{place}"), call]);
        }
        for target in [
            json!({"channel": ROOM, "thread": "301"}),
            json!({"channel": "501"}),
        ] {
            let mut typing = target;
            typing["op"] = json!("typing");
            assert_eq!(run(&api, typing).await, Err(Fault::Forbidden));
        }
        assert!(mock.names().iter().all(|call| call.starts_with("GET ")));
        for (message, emoji) in [("201", "a/b"), ("201", ""), ("../1", "a")] {
            let react = json!({"op": "react", "channel": ROOM, "message": message, "emoji": emoji});
            assert_eq!(run(&api, react).await, Err(Fault::Invalid));
        }
        assert!(mock.take().is_empty());
    }

    #[tokio::test]
    async fn a_long_reply_is_split_and_references_its_message_once() {
        let (mock, api) = mock().await;
        let post = "POST /channels/100/messages";
        mock.answer(post, 200, json!({"id": "400"}));
        mock.answer(post, 200, json!({"id": "401"}));
        let text = format!("{}\n{}", "a".repeat(1500), "b".repeat(1500));
        let reply = json!({"op": "reply", "channel": ROOM, "message": "201", "text": text});
        assert_eq!(run(&api, reply).await, Ok("400".to_owned()));
        let calls = mock.take();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].1["content"], "a".repeat(1500));
        assert_eq!(calls[0].1["message_reference"]["message_id"], "201");
        assert_eq!(calls[1].1["content"], "b".repeat(1500));
        assert!(calls[1].1["message_reference"].is_null());
    }

    #[test]
    fn a_session_outlives_one_change_only() {
        let mut c = connection();
        c.id = "e".repeat(32);
        let mut kept = Kept::take(&c);
        assert!(kept.session.is_none());
        kept.session = Some(Session {
            id: "session-1".into(),
            url: GATEWAY.into(),
            seq: Some(3),
            user: BOT.into(),
        });
        drop(kept);
        for (revision, resumed) in [(1, true), (2, true), (4, false), (4, false)] {
            c.revision = revision;
            assert_eq!(Kept::take(&c).session.is_some(), resumed, "{revision}");
        }
    }

    #[test]
    fn pieces_fit_without_losing_text() {
        assert_eq!(pieces(" \n "), Err(Fault::Invalid));
        assert_eq!(pieces(" a\nb "), Ok(vec!["a\nb"]));
        // An early line end is no reason for a short piece.
        let text = format!("a\n{} {}", "b".repeat(1900), "c".repeat(200));
        let cut = pieces(&text).expect("pieces");
        assert_eq!(cut, [&text[..1902], &text[1903..]]);
        // Characters count, not bytes.
        let full = "\u{ac00}".repeat(MAX_SAY_CHARS * MAX_PIECES);
        let cut = pieces(&full).expect("pieces");
        assert!(cut.iter().all(|cut| cut.chars().count() == MAX_SAY_CHARS));
        assert_eq!(cut.concat(), full);
        assert_eq!(pieces(&format!("{full}x")), Err(Fault::Invalid));
    }
}
