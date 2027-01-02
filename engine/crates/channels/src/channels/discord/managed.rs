//! Discord for the connections kept in the database ([`registry`]), many
//! rooms per bot: [`validate`] names the bot of a token, [`listen`] runs one
//! Gateway session, [`execute`] sends one operation, [`prepare`] opens the
//! thread of an answer that is still to be written, [`directory()`] lists
//! readable channels, and [`history()`] reads older messages of one place.
//!
//! A room is always a parent channel, a forum included. Which channel a
//! thread belongs to is asked from the REST API: once per session for
//! incoming messages, and again for every write, so a connection never
//! reaches a thread of a channel it does not allow. IDs of channels,
//! threads, and direct messages look alike, so a connection open to all
//! rooms also asks what a channel is before it writes there.
//!
//! What other bots and webhooks post, embeds and components included, and
//! edits are read only where the rules say so. An edit that Discord reports
//! in part is read again as a whole.
//!
//! [`registry`]: crate::channels::registry

mod directory;
mod extended;
mod history;

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::hash::{BuildHasher, RandomState};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use reqwest::Method;
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};

use super::{
    GATEWAY, HANDSHAKE, Handler, Link, MAX_INCOMING_CHARS, MAX_SAY_CHARS, Replay, Session,
    Sessions, TEXT_TYPES, reaction, snowflake,
};
use crate::channels::commands::Operation;
use crate::channels::registry::{Config, Connection, Secrets};
use crate::channels::{Channels, Inbox, mocked, policy};
use crate::text::{chat_links, invisible};
use crate::{Fault, guard, outbound, risk};

pub use directory::directory;
pub use extended::{platform_execute, platform_read, postable};
pub use history::history;

/// Time for one lookup while the Gateway session waits for it.
const LOOKUP: Duration = Duration::from_secs(5);
/// Pause before the second and last try of such a lookup, or of one for a
/// thread that could not be started.
const RETRY: Duration = Duration::from_millis(500);
/// Channels remembered per session.
const MAX_CHANNELS: usize = 4096;
/// Messages whose text is recognized per session.
const MAX_TEXTS: usize = 4096;
/// Most messages one text is split into.
const MAX_PIECES: usize = 10;
/// Longest name of an author, in characters: that of a webhook. People's
/// have at most 32.
const MAX_NAME_CHARS: usize = 80;
/// Longest name given to a new thread, in characters; Discord takes 100.
const MAX_TITLE_CHARS: usize = 80;
/// The name of a thread whose message has no text fit for one.
const UNTITLED: &str = "대화";
/// The type of a one-to-one direct message channel.
const DIRECT: u64 = 1;
/// The types of what a bot answers to a command, beside [`TEXT_TYPES`].
const COMMAND_TYPES: [u64; 2] = [20, 23];
/// The flag of a message that consists of components alone.
const COMPONENTS_V2: u64 = 1 << 15;
/// What an edit event has unless it holds only a part of the message.
const WHOLE: [&str; 6] = [
    "author",
    "type",
    "content",
    "embeds",
    "mentions",
    "mention_roles",
];

static CLIENT: LazyLock<Result<reqwest::Client, Fault>> = LazyLock::new(outbound::client);

impl Sessions {
    fn lock(&self) -> MutexGuard<'_, BTreeMap<String, Replay>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// End replay eligibility when the supervisor stops a connection, not
    /// when an unrelated policy edit increments its settings revision.
    pub fn forget(&self, id: &str) {
        self.lock().remove(id);
    }
}

fn link(s: &Secrets) -> Result<Link, Fault> {
    // Tests reach their own mock or nothing.
    #[cfg(any(test, feature = "testing"))]
    let mock = super::TEST_API
        .try_with(Clone::clone)
        .ok()
        .or_else(crate::channels::mocks::Loopback::discord)
        .map(|api| api.to_string());
    #[cfg(not(any(test, feature = "testing")))]
    let mock: Option<String> = None;
    let api = match mock {
        Some(mock) => mock,
        None if mocked() => return Err(Fault::Unavailable),
        None => super::API.to_owned(),
    };
    let client = CLIENT.as_ref().map_err(|fault| *fault)?.clone();
    Link::new(client, s.token.clone(), &api, GATEWAY, HANDSHAKE)
}

/// The user ID of the bot `s` signs in. A token Discord refuses, or one of
/// a person, is `Invalid`.
pub async fn validate(s: &Secrets) -> Result<String, Fault> {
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
pub async fn listen(
    channels: &Channels,
    inbox: &dyn Inbox,
    c: &Connection,
    s: &Secrets,
) -> Result<(), Fault> {
    let link = link(s)?;
    let live = Live {
        inbox,
        intake: Intake::new(&link, c),
    };
    let mut kept = Kept::take(&channels.managed.sessions, c);
    link.run(&live, &mut kept.session).await
}

/// The session of `c` while it runs, put back into [`Sessions`] when it
/// ends, also by the abort that follows a changed configuration.
struct Kept<'a> {
    sessions: &'a Sessions,
    c: &'a Connection,
    session: Option<Session>,
    lifetime: Arc<()>,
}

impl<'a> Kept<'a> {
    /// Policy revisions do not replace a provider session. Only the
    /// supervisor ending this connection invalidates its replay position.
    fn take(sessions: &'a Sessions, c: &'a Connection) -> Self {
        let mut saved = sessions.lock();
        let replay = saved.entry(c.id.clone()).or_default();
        Self {
            sessions,
            c,
            session: replay.session.take(),
            lifetime: Arc::clone(&replay.lifetime),
        }
    }
}

impl Drop for Kept<'_> {
    fn drop(&mut self) {
        if let Some(replay) = self.sessions.lock().get_mut(&self.c.id)
            && Arc::ptr_eq(&replay.lifetime, &self.lifetime)
        {
            replay.session = self.session.take();
        }
    }
}

struct Live<'a> {
    inbox: &'a dyn Inbox,
    intake: Intake<'a>,
}

#[async_trait::async_trait]
impl Handler for Live<'_> {
    fn ready(&self, user: &str) -> Result<(), Fault> {
        let c = self.intake.c;
        if user != c.identity {
            return Err(Fault::Forbidden);
        }
        self.inbox.connected();
        Ok(())
    }

    async fn message(&self, data: &Value, _user: Option<&str>) -> Result<(), Fault> {
        let c = self.inbox.connection().await?;
        let intake = self.intake.updated(&c);
        self.accept(&c, intake.incoming(data).await).await
    }

    async fn edited(&self, data: &Value) -> Result<(), Fault> {
        let c = self.inbox.connection().await?;
        let intake = self.intake.updated(&c);
        self.accept(&c, intake.edited(data).await).await
    }
}

impl Live<'_> {
    async fn accept(
        &self,
        c: &Connection,
        heard: Result<Option<policy::Incoming>, Fault>,
    ) -> Result<(), Fault> {
        match heard {
            Ok(Some(message)) => self.inbox.accept(c, message).await,
            Ok(None) => Ok(()),
            // A deleted channel stays unknown, so replaying the event would
            // never end.
            Err(fault) => {
                tracing::warn!(fault = %fault, "discord lookup failed; message dropped");
                Ok(())
            }
        }
    }
}

/// Turns the events of one session into messages for the policy.
struct Intake<'a> {
    link: &'a Link,
    c: &'a Connection,
    channels: Arc<Mutex<HashMap<String, Channel>>>,
    /// A hash of what each message said last, by its ID.
    texts: Arc<Mutex<HashMap<String, u64>>>,
    hasher: RandomState,
}

/// What the REST API says of a channel; for the uses here it never changes.
#[derive(Clone)]
struct Channel {
    kind: u64,
    guild: Option<String>,
    /// Of a thread only.
    parent: Option<String>,
}

impl<'a> Intake<'a> {
    fn new(link: &'a Link, c: &'a Connection) -> Self {
        Self {
            link,
            c,
            channels: Arc::default(),
            texts: Arc::default(),
            hasher: RandomState::new(),
        }
    }

    /// Keep provider lookup and edit caches while replacing only policy.
    fn updated<'b>(&'b self, c: &'b Connection) -> Intake<'b> {
        Intake {
            link: self.link,
            c,
            channels: Arc::clone(&self.channels),
            texts: Arc::clone(&self.texts),
            hasher: self.hasher.clone(),
        }
    }

    /// The new message in `data` if someone allowed wrote it in an allowed
    /// room, a thread of one, or, with direct messages on, to the bot
    /// itself. An error means something could not be looked up.
    async fn incoming(&self, data: &Value) -> Result<Option<policy::Incoming>, Fault> {
        self.read(data, false).await
    }

    /// The edited message in `data`, as [`Self::incoming`], if its rules
    /// read edits and its text changed. The text may have become empty.
    async fn edited(&self, data: &Value) -> Result<Option<policy::Incoming>, Fault> {
        let config = &self.c.config;
        let (Some(id), Some(channel)) = (id(&data["id"]), id(&data["channel_id"])) else {
            return Ok(None);
        };
        // Without any, nothing that is read here changed.
        let changed = ["content", "embeds", "components"]
            .iter()
            .any(|key| data.get(key).is_some());
        if !changed || !self.any(|rules| rules.read_edits) {
            return Ok(None);
        }
        let composed = data["flags"]
            .as_u64()
            .is_some_and(|flags| flags & COMPONENTS_V2 != 0);
        let whole = WHOLE.iter().all(|key| !data[*key].is_null())
            && (!composed || !data["components"].is_null());
        if whole && !data["guild_id"].is_null() {
            return self.read(data, true).await;
        }

        // A part without a server need not be a direct message.
        let found = self.channel(channel).await?;
        let direct = found.kind == DIRECT;
        let rules = if direct {
            Some(&config.rules).filter(|rules| rules.dm)
        } else {
            self.room(channel, &found)
                .map(|(room, _)| config.rules_for(&room))
        };
        if !rules.is_some_and(|rules| rules.read_edits) {
            return Ok(None);
        }
        let mut message = if whole {
            data.clone()
        } else {
            let mut message = self.get(&["channels", channel, "messages", id]).await?;
            let author = &data["author"]["id"];
            if message["id"] != id
                || message["channel_id"] != channel
                || (!author.is_null() && message["author"]["id"] != *author)
            {
                return Err(Fault::Unavailable);
            }
            // The REST API does not tell these two.
            message["member"] = data["member"].clone();
            message["guild_id"] = data["guild_id"].clone();
            message
        };
        if message["guild_id"].is_null() && !direct {
            message["guild_id"] = json!(found.guild.ok_or(Fault::Unavailable)?);
        }
        self.read(&message, true).await
    }

    async fn read(&self, data: &Value, edited: bool) -> Result<Option<policy::Incoming>, Fault> {
        let config = &self.c.config;
        let me = self.c.identity.as_str();
        let Some(said) = Post::of(data, me).filter(|said| edited || !said.text.trim().is_empty())
        else {
            return Ok(None);
        };
        let Some(channel) = id(&data["channel_id"]) else {
            return Ok(None);
        };
        let dm = data["guild_id"].is_null();
        let mut roles = roles(&data["member"]);
        let (room, thread) = if dm {
            let allowed = config.rules.dm
                && config.allows_user(said.author, &[], true)
                && (!edited || config.rules.read_edits);
            if said.bot || said.webhook || !allowed {
                return Ok(None);
            }
            (channel.to_owned(), None)
        } else {
            let Some(guild) = id(&data["guild_id"]) else {
                return Ok(None);
            };
            let allows = |roles: &[String]| config.allows_user(said.author, roles, false);
            // A webhook has no roles; anyone else's are asked for if they
            // are missing and matter.
            let unsure = roles.is_none() && !said.webhook && roles_decide(config, said.author);
            // Checked before any lookup, so strangers cannot cause requests.
            if !(unsure || allows(roles.as_deref().unwrap_or_default()))
                || !self.any(|rules| said.read_by(rules))
            {
                return Ok(None);
            }
            let found = self.channel(channel).await?;
            let Some((room, thread)) = self.room(channel, &found) else {
                return Ok(None);
            };
            let rules = config.rules_for(&room);
            if !said.read_by(rules) || (edited && !rules.read_edits) {
                return Ok(None);
            }
            if unsure {
                let member = timeout(LOOKUP, self.link.member(guild, said.author))
                    .await
                    .map_err(|_| Fault::Unavailable)??;
                if !allows(&member) {
                    return Ok(None);
                }
                roles = Some(member);
            }
            (room, thread)
        };
        // Discord also reports a link preview or a pin as an edit.
        if self.any(|rules| rules.read_edits) && self.repeats(said.id, &said.text) && edited {
            return Ok(None);
        }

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
        let named = || {
            said.content.contains(&format!("<@{me}>"))
                || said.content.contains(&format!("<@!{me}>"))
        };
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
            sender_name: author_name(data),
            roles: roles.unwrap_or_default(),
            text: said.text.into_owned(),
            trigger_bytes: said.trigger_bytes,
            dm,
            mentioned,
            replied,
            other_mention,
            bot: said.bot,
            webhook: said.webhook,
            edited,
            team: None,
        }))
    }

    /// Whether the rules of any place pass `test`.
    fn any(&self, test: impl Fn(&policy::Rules) -> bool) -> bool {
        let config = &self.c.config;
        test(&config.rules) || config.overrides.values().any(test)
    }

    /// The room and, for a thread, the thread that server channel `id` is,
    /// if the connection allows both.
    fn room(&self, id: &str, channel: &Channel) -> Option<(String, Option<String>)> {
        let config = &self.c.config;
        let (room, thread) = match &channel.parent {
            Some(parent) => (parent.as_str(), Some(id.to_owned())),
            None => (id, None),
        };
        let allowed = config.allows_room(room)
            && (!config.all_rooms
                || (config.allows_room(id) && (thread.is_some() || regular(channel.kind))));
        allowed.then(|| (room.to_owned(), thread))
    }

    /// Remembers that message `id` says `text`; whether it did before.
    fn repeats(&self, id: &str, text: &str) -> bool {
        let hash = self.hasher.hash_one(text);
        let mut texts = self.texts.lock().unwrap_or_else(PoisonError::into_inner);
        if texts.len() >= MAX_TEXTS {
            texts.clear();
        }
        texts.insert(id.to_owned(), hash) == Some(hash)
    }

    async fn channel(&self, channel: &str) -> Result<Channel, Fault> {
        if let Some(known) = self.channels().get(channel) {
            return Ok(known.clone());
        }
        let found = match self.lookup(channel).await {
            Err(Fault::Unavailable | Fault::Limited) => {
                sleep(RETRY).await;
                self.lookup(channel).await
            }
            found => found,
        }?;
        let found = Channel {
            kind: found["type"].as_u64().ok_or(Fault::Unavailable)?,
            guild: id(&found["guild_id"]).map(str::to_owned),
            parent: parent(&found)?.map(str::to_owned),
        };
        let mut channels = self.channels();
        if channels.len() >= MAX_CHANNELS {
            channels.clear();
        }
        channels.insert(channel.to_owned(), found.clone());
        Ok(found)
    }

    async fn lookup(&self, channel: &str) -> Result<Value, Fault> {
        timeout(LOOKUP, self.link.channel(channel))
            .await
            .map_err(|_| Fault::Unavailable)?
    }

    async fn get(&self, path: &[&str]) -> Result<Value, Fault> {
        timeout(LOOKUP, self.link.call(Method::GET, path, None))
            .await
            .map_err(|_| Fault::Unavailable)?
    }

    fn channels(&self) -> MutexGuard<'_, HashMap<String, Channel>> {
        self.channels.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What someone wrote in one message.
struct Post<'a> {
    id: &'a str,
    author: &'a str,
    content: &'a str,
    /// The content and, of a bot or webhook, its embeds and components.
    text: Cow<'a, str>,
    /// Bytes of provider-authored text before file metadata was appended.
    trigger_bytes: Option<usize>,
    /// Never together with `webhook`.
    bot: bool,
    webhook: bool,
}

impl<'a> Post<'a> {
    /// As [`Self::written`], and `None` for messages of the bot `me`, also
    /// through a webhook of its own.
    fn of(data: &'a Value, me: &str) -> Option<Self> {
        Self::written(data).filter(|said| {
            said.author != me && !((said.bot || said.webhook) && data["application_id"] == me)
        })
    }

    /// `None` for system messages and too long ones.
    fn written(data: &'a Value) -> Option<Self> {
        let from = &data["author"];
        let author = id(&from["id"])?;
        let content = data["content"].as_str()?;
        // What a bot answers to a command carries its application's ID here.
        let hooked = !data["webhook_id"].is_null();
        let webhook = hooked && data["webhook_id"] != data["application_id"];
        let bot = !webhook && (hooked || from["bot"] == true);
        let automated = bot || webhook;
        let kind = data["type"].as_u64()?;
        let heard = from["system"] != true
            && (TEXT_TYPES.contains(&kind) || (automated && COMMAND_TYPES.contains(&kind)))
            && (content.chars().count() <= MAX_INCOMING_CHARS);
        if !heard {
            return None;
        }
        let source = if automated {
            with_rich(content, data)
        } else {
            Cow::Borrowed(content)
        };
        let trigger_bytes = source.len();
        let text = with_files(source, &data["attachments"]);
        let trigger_bytes = (text.len() != trigger_bytes).then_some(trigger_bytes);
        Some(Self {
            id: id(&data["id"])?,
            author,
            content,
            text,
            trigger_bytes,
            bot,
            webhook,
        })
    }

    /// Whether `rules` read this kind of author.
    fn read_by(&self, rules: &policy::Rules) -> bool {
        (!self.bot || rules.read_bots) && (!self.webhook || rules.read_webhooks)
    }
}

/// What the author of the message `data` goes by: their display name, else
/// their username, else their name in the server. Skips a name that is too
/// long, shows nothing, or looks like a credential.
fn author_name(data: &Value) -> Option<String> {
    let author = &data["author"];
    [
        &author["global_name"],
        &author["username"],
        &data["member"]["nick"],
    ]
    .into_iter()
    .filter_map(Value::as_str)
    .filter(|name| name.chars().count() <= MAX_NAME_CHARS)
    .find_map(|name| {
        let name: String = name.chars().filter(|c| !invisible(*c)).collect();
        let name = name.trim();
        (!name.is_empty() && guard::check(name).is_ok()).then(|| name.to_owned())
    })
}

/// `content` followed by safe attachment metadata; never includes a URL.
fn with_files<'a>(text: Cow<'a, str>, attachments: &Value) -> Cow<'a, str> {
    let Some(files) = attachments.as_array().filter(|files| !files.is_empty()) else {
        return text;
    };
    let text = text.into_owned();
    let mut out = text;
    for file in files {
        let (Some(id), Some(name), Some(size)) = (
            file["id"].as_str().filter(|v| snowflake(v)),
            file["filename"].as_str(),
            file["size"].as_u64(),
        ) else {
            continue;
        };
        let name: String = name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or("file")
            .chars()
            .filter(|c| !c.is_control())
            .take(180)
            .collect();
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&format!("[attachment id={id} name={name} size={size}]"));
    }
    Cow::Owned(out)
}

/// `content` followed by the text of the embeds and components in `data`
/// that its author wrote, one part per line; link previews are left out.
fn with_rich<'a>(content: &'a str, data: &Value) -> Cow<'a, str> {
    let mut text = Cow::Borrowed(content);
    let mut add = |part: &str| {
        let part = part.trim();
        if !part.is_empty() {
            let text = text.to_mut();
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(part);
        }
    };
    let written = |embed: &&Value| embed["type"].is_null() || embed["type"] == "rich";
    let embeds = data["embeds"].as_array().into_iter().flatten();
    for embed in embeds.filter(written) {
        for part in [
            &embed["author"]["name"],
            &embed["title"],
            &embed["url"],
            &embed["description"],
        ] {
            add(part.as_str().unwrap_or_default());
        }
        for field in embed["fields"].as_array().into_iter().flatten() {
            let name = field["name"].as_str().unwrap_or_default();
            let value = field["value"].as_str().unwrap_or_default();
            add(&format!("{name}: {value}"));
        }
        add(embed["footer"]["text"].as_str().unwrap_or_default());
    }
    displayed(&data["components"], &mut add);
    text
}

/// Hands `add` the text shown in `components`, also in nested ones, and what
/// describes the parts of a gallery or a list to unfold: no buttons or menus.
fn displayed(components: &Value, add: &mut dyn FnMut(&str)) {
    for component in components.as_array().into_iter().flatten() {
        add(component["content"].as_str().unwrap_or_default());
        displayed(&component["components"], add);
        for item in component["items"].as_array().into_iter().flatten() {
            for key in ["label", "description"] {
                add(item[key].as_str().unwrap_or_default());
            }
            displayed(&item["components"], add);
        }
    }
}

fn id(value: &Value) -> Option<&str> {
    value.as_str().filter(|id| snowflake(id))
}

/// Whether it depends on the roles of `user` if `config` lets them write in
/// a server.
fn roles_decide(config: &Config, user: &str) -> bool {
    let listed = if config.all_users {
        &config.blocked_roles
    } else {
        &config.roles
    };
    config.allows_user(user, &[], false) != config.allows_user(user, listed, false)
}

/// The roles of a server member, `None` if `member` does not tell them.
fn roles(member: &Value) -> Option<Vec<String>> {
    let roles = member["roles"].as_array()?;
    // A missing role could hide a deny overwrite or a blocked role.
    roles
        .iter()
        .map(|role| id(role).map(str::to_owned))
        .collect()
}

/// Sends `op` for `c` and answers the ID of the (first) message posted by
/// `send` and `reply`, else a fixed text.
///
/// The room must be a channel `c` allows or, for an answer to a direct
/// message, that of an allowed user; a thread must belong to the room.
/// Anything else is `Forbidden` and nothing is posted. A `reply` whose thread
/// is its own message starts that thread, or uses it if it exists; one that is
/// `prepared` only uses it. For the other operations `thread` is where the
/// message already is.
pub async fn execute(c: &Connection, s: &Secrets, op: &Operation) -> Result<String, Fault> {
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

/// Opens the thread of `message`, which says `text`, in `room`, or finds it if
/// it exists. The room is checked as for [`execute`], and nothing is posted.
pub async fn prepare(
    c: &Connection,
    s: &Secrets,
    room: &str,
    message: &str,
    text: &str,
) -> Result<(), Fault> {
    let link = link(s)?;
    let op = Operation {
        op: "reply".to_owned(),
        channel: room.to_owned(),
        message: message.to_owned(),
        thread: Some(message.to_owned()),
        ..Operation::default()
    };
    if place(&link, c, &op).await?.fresh {
        link.start(room, message, &subject(text)).await?;
    }
    Ok(())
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
    let config = &c.config;
    if op.dm {
        if op.op == "send" || op.thread.is_some() || !config.rules.dm {
            return Err(Fault::Forbidden);
        }
        let channel = link.channel(room).await?;
        let allowed = channel["type"] == DIRECT
            && channel["recipients"].as_array().is_some_and(|people| {
                !people.is_empty()
                    && people.iter().all(|person| {
                        id(&person["id"]).is_some_and(|id| config.allows_user(id, &[], true))
                    })
            });
        return allowed.then(|| at(room)).ok_or(Fault::Forbidden);
    }
    let excluded = |id: &str| config.all_rooms && !config.allows_room(id);
    if !config.allows_room(room) || op.thread.as_deref().is_some_and(excluded) {
        return Err(Fault::Forbidden);
    }
    match op.thread.as_deref() {
        None if !config.all_rooms => Ok(at(room)),
        Some(thread) if op.prepared || thread != op.message => {
            let found = link.thread(thread, room).await?;
            // People who see a room need not see its private threads.
            let reads = matches!(op.op.as_str(), "attachments" | "read_file");
            if reads && !op.bound && found["type"] == history::PRIVATE {
                return Err(Fault::Forbidden);
            }
            Ok(at(thread))
        }
        thread => {
            let channel = link.channel(room).await?;
            // What `rooms` does not name may be a thread of an excluded
            // room, or a direct message.
            if config.all_rooms && !channel["type"].as_u64().is_some_and(regular) {
                return Err(Fault::Forbidden);
            }
            match thread {
                None => Ok(at(room)),
                // A forum post has the ID of its first message, which is in
                // the post; anywhere else that message is in the room.
                Some(thread) if forum(&channel) => {
                    link.thread(thread, room).await?;
                    Ok(at(thread))
                }
                Some(_) => Ok(Place {
                    channel: room,
                    fresh: true,
                }),
            }
        }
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
        link.start(channel, &op.message, &title(&op.text)).await?;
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
        if reply && !place.fresh && !op.prepared && first.is_none() {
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

    /// The roles of `user` in `guild`.
    async fn member(&self, guild: &str, user: &str) -> Result<Vec<String>, Fault> {
        let path = ["guilds", guild, "members", user];
        let member = self.call(Method::GET, &path, None).await?;
        roles(&member)
            .filter(|_| member["user"]["id"] == user)
            .ok_or(Fault::Unavailable)
    }

    /// The thread `id`, `Forbidden` unless it is one of `room`.
    async fn thread(&self, id: &str, room: &str) -> Result<Value, Fault> {
        let thread = self.channel(id).await?;
        if parent(&thread)? == Some(room) {
            Ok(thread)
        } else {
            Err(Fault::Forbidden)
        }
    }

    /// Starts the thread of `message` in `room`, which gets the message's
    /// ID, or finds the one started before or by another bot meanwhile.
    async fn start(&self, room: &str, message: &str, name: &str) -> Result<(), Fault> {
        let path = ["channels", room, "messages", message, "threads"];
        let body = json!({"name": name});
        match self.call(Method::POST, &path, Some(&body)).await {
            Ok(made) if made["id"] == message && parent(&made)? == Some(room) => Ok(()),
            Ok(_) => Err(Fault::Unavailable),
            Err(fault) => {
                let found = match self.thread(message, room).await {
                    Err(Fault::Unavailable | Fault::Limited) => {
                        sleep(RETRY).await;
                        self.thread(message, room).await
                    }
                    found => found,
                };
                found.map(drop).map_err(|_| fault)
            }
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

/// Whether channels of this type are rooms: text, voice, announcement,
/// stage, forum, and media channels of a server.
fn regular(kind: u64) -> bool {
    matches!(kind, 0 | 2 | 5 | 13 | 15 | 16)
}

/// A forum or media channel, which holds posts and no messages.
fn forum(channel: &Value) -> bool {
    matches!(channel["type"].as_u64(), Some(15 | 16))
}

/// The name of the thread opened on a message that says `text`: the start of
/// its first line with words, or [`UNTITLED`] if there is none or it may
/// carry a secret, which would outlive the deletion of the message.
fn subject(text: &str) -> String {
    let shown = chat_links::titles(text);
    let line = shown
        .lines()
        .map(plain)
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    let kept = !line.is_empty()
        && guard::check(text).is_ok()
        && guard::check(&line).is_ok()
        && !risk::text_sensitive(&line);
    if kept {
        title(&line)
    } else {
        UNTITLED.to_owned()
    }
}

/// `line` without Discord's markup, which a thread name shows as it is
/// written, and without invisible characters.
fn plain(line: &str) -> String {
    let mut text = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(start) = rest.find('<') {
        text.push_str(&rest[..start]);
        let tail = &rest[start + 1..];
        match tail.find(['<', '>']) {
            Some(end) if tail[end..].starts_with('>') && markup(&tail[..end]) => {
                text.push(' ');
                rest = &tail[end + 1..];
            }
            _ => {
                text.push('<');
                rest = tail;
            }
        }
    }
    text.push_str(rest);
    let words = text.split_whitespace().map(|word| {
        let shown = word.chars().filter(|c| !invisible(*c));
        shown.collect::<String>()
    });
    words
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether `<tag>` is a mention, a custom emoji, or a timestamp.
fn markup(tag: &str) -> bool {
    !tag.contains(char::is_whitespace)
        && ["@", "#", ":", "a:", "t:"]
            .iter()
            .any(|start| tag.starts_with(start))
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
pub(super) mod tests {
    mod reload;

    use std::collections::VecDeque;
    #[test]
    fn incoming_bot_files_are_safe_metadata_and_file_only_messages_are_readable() {
        let post = json!({
            "id": "11", "channel_id": "100", "type": 0, "content": "",
            "author": {"id": "12", "bot": true},
            "attachments": [{"id": "13", "filename": "../secretname.png", "size": 42,
                "url": "https://cdn.discordapp.com/private?ex=secret"}]
        });
        let said = Post::written(&post).expect("bot file-only message");
        assert!(said.text.contains("id=13"));
        assert!(said.text.contains("name=secretname.png"));
        assert!(said.text.contains("size=42"));
        assert!(!said.text.contains("cdn.discordapp.com"));
        assert!(!said.text.contains("secret?ex"));
    }

    #[test]
    fn human_messages_include_file_metadata_without_urls() {
        let post = json!({
            "id": "11", "channel_id": "100", "type": 0, "content": "hello",
            "author": {"id": "12"},
            "attachments": [{"id": "13", "filename": "image.png", "size": 42,
                "url": "https://cdn.discordapp.com/private"}]
        });
        let said = Post::written(&post).expect("human message");
        assert_eq!(said.content, "hello");
        assert_eq!(said.trigger_bytes, Some("hello".len()));
        assert!(said.text.starts_with("hello"));
        assert!(
            said.text
                .contains("[attachment id=13 name=image.png size=42]")
        );
        assert!(!said.text.contains("cdn.discordapp.com"));

        let file_only = json!({
            "id": "14", "channel_id": "100", "type": 0, "content": "",
            "author": {"id": "12"},
            "attachments": [{"id": "15", "filename": "report.pdf", "size": 84,
                "url": "https://cdn.discordapp.com/private"}]
        });
        let said = Post::written(&file_only).expect("human file-only message");
        assert!(said.content.is_empty());
        assert_eq!(said.trigger_bytes, Some(0));
        assert_eq!(said.text, "[attachment id=15 name=report.pdf size=84]");
    }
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
    pub(super) const BOT: &str = "900";
    pub(super) const ROOM: &str = "100";
    pub(super) const FORUM: &str = "150";
    pub(super) const USER: &str = "7";
    pub(super) const ROLE: &str = "70";

    /// Answers each `METHOD /path?query` with its statuses and bodies in
    /// turn, the last one for good, and anything else with 404.
    #[derive(Default)]
    pub(super) struct Mock {
        answers: Mutex<HashMap<String, VecDeque<(u16, Value)>>>,
        calls: Mutex<Vec<(String, Value)>>,
        pub(super) raw: Mutex<Vec<(String, String, Vec<u8>)>>,
    }

    impl Mock {
        pub(super) fn answer(&self, call: &str, status: u16, body: Value) {
            let mut answers = self.answers.lock().expect("answers");
            let queue = answers.entry(call.to_owned()).or_default();
            queue.push_back((status, body));
        }

        /// The calls since the last time.
        fn take(&self) -> Vec<(String, Value)> {
            std::mem::take(&mut *self.calls.lock().expect("calls"))
        }

        pub(super) fn names(&self) -> Vec<String> {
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
        if uri.path() == "/cdnfile" {
            assert!(!headers.contains_key(header::AUTHORIZATION));
            return (StatusCode::OK, "verified binary".to_owned());
        }
        assert_eq!(headers[header::AUTHORIZATION], format!("Bot {TOKEN}"));
        let agent = headers[header::USER_AGENT].to_str().expect("agent");
        assert!(agent.starts_with("DiscordBot (https://"), "{agent}");
        let call = format!("{method} {uri}");
        mock.raw.lock().expect("raw").push((
            call.clone(),
            headers
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_owned(),
            body.to_vec(),
        ));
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
    pub(super) async fn mock() -> (Arc<Mock>, Url) {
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

    pub(super) fn connection() -> Connection {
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

    pub(super) fn secrets() -> Secrets {
        Secrets {
            token: TOKEN.into(),
            app_token: String::new(),
        }
    }

    async fn run(api: &Url, op: Value) -> Result<String, Fault> {
        run_as(&connection(), api, op).await
    }

    /// Runs `op`; `dm` in it stands for the field only the engine can set.
    async fn run_as(c: &Connection, api: &Url, mut op: Value) -> Result<String, Fault> {
        let dm = op.as_object_mut().and_then(|op| op.remove("dm"));
        let mut op: Operation = serde_json::from_value(op).expect("operation");
        op.dm = dm == Some(Value::Bool(true));
        TEST_API
            .scope(api.clone(), execute(c, &secrets(), &op))
            .await
    }

    /// Open to everyone everywhere but room 101, thread 302, user 9, and
    /// role 71, with lists that must not count.
    pub(super) fn open() -> Connection {
        let mut c = connection();
        let ids = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect();
        c.config.all_rooms = true;
        c.config.all_users = true;
        c.config.rooms = ids(&["101"]);
        c.config.users = ids(&["9"]);
        c.config.roles = ids(&["71"]);
        c.config.blocked_rooms = ids(&["101", "302"]);
        c.config.blocked_users = ids(&["9"]);
        c.config.blocked_roles = ids(&["71"]);
        c
    }

    async fn linked(api: &Url) -> Link {
        TEST_API
            .scope(api.clone(), async { link(&secrets()) })
            .await
            .expect("link")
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
    async fn an_open_connection_keeps_its_exceptions() {
        let (mock, api) = mock().await;
        mock.answer(
            "GET /channels/302",
            200,
            json!({"id": "302", "type": 11, "parent_id": ROOM}),
        );
        mock.answer("GET /channels/40", 200, json!({"id": "40", "type": 4}));
        let link = linked(&api).await;
        let c = open();
        let intake = Intake::new(&link, &c);
        let heard = async |extra| intake.incoming(&event(extra)).await.expect("lookup");
        let stranger = json!({"id": "8"});

        for ignored in [
            json!({"author": {"id": "9"}}),
            json!({"author": stranger, "member": {"roles": [ROLE, "71"]}}),
            json!({"author": {"id": "9"}, "channel_id": "500", "guild_id": null}),
        ] {
            assert!(heard(ignored.clone()).await.is_none(), "{ignored}");
        }
        assert!(mock.take().is_empty());
        for channel in ["101", "301", "302", "40", "500"] {
            let ignored = heard(json!({"author": stranger, "channel_id": channel})).await;
            assert!(ignored.is_none(), "{channel}");
        }

        let message = heard(json!({"author": stranger})).await.expect("room");
        assert_eq!((message.room.as_str(), message.thread), (ROOM, None));
        let message = heard(json!({"author": stranger, "channel_id": "300"})).await;
        let message = message.expect("thread");
        assert_eq!(message.thread.as_deref(), Some("300"));
        let direct = json!({"author": stranger, "channel_id": "501", "guild_id": null});
        assert!(heard(direct).await.expect("direct message").dm);
        mock.take();

        // Roles that are not told are asked for, and never assumed.
        let member = "GET /guilds/1/members/8";
        let unknown = json!({"author": stranger, "member": null});
        let refused = intake.incoming(&event(unknown.clone())).await;
        assert_eq!(refused.err(), Some(Fault::Unavailable));
        for (role, allowed) in [("71", false), (ROLE, true)] {
            mock.answers.lock().expect("answers").remove(member);
            mock.answer(member, 200, json!({"user": stranger, "roles": [role]}));
            assert_eq!(heard(unknown.clone()).await.is_some(), allowed, "{role}");
        }
    }

    #[tokio::test]
    async fn the_name_of_the_sender_comes_with_the_message() {
        let (mock, api) = mock().await;
        let link = linked(&api).await;
        let c = connection();
        let intake = Intake::new(&link, &c);
        let secret = format!("ghp_{}", "Ab1".repeat(12));
        let long = "n".repeat(MAX_NAME_CHARS + 1);
        // The display name, the username, and the name in the server.
        for (names, expected) in [
            (json!(["다니엘", "daniel", "Dan"]), Some("다니엘")),
            (json!([null, "daniel", "Dan"]), Some("daniel")),
            (json!([null, null, "Dan"]), Some("Dan")),
            // Names cannot start a line or hide text.
            (json!([" Dan\n\u{202E}iel ", "x", "y"]), Some("Daniel")),
            (json!(["\u{200B} ", "daniel", null]), Some("daniel")),
            (json!([long, "daniel", null]), Some("daniel")),
            (json!([secret, "daniel", null]), Some("daniel")),
            (json!([secret, secret, null]), None),
            (json!([null, null, null]), None),
        ] {
            let data = event(json!({
                "channel_id": "500", "guild_id": null,
                "author": {"id": USER, "global_name": names[0], "username": names[1]},
                "member": {"nick": names[2]},
            }));
            let heard = intake.incoming(&data).await.expect("no lookup");
            let heard = heard.expect("direct message");
            assert_eq!(heard.sender, USER);
            assert_eq!(heard.sender_name.as_deref(), expected, "{data}");
        }
        assert!(mock.take().is_empty(), "a name caused a lookup");
    }

    #[tokio::test]
    async fn bots_and_webhooks_are_read_with_their_embeds_where_rules_say_so() {
        let (mock, api) = mock().await;
        let link = linked(&api).await;
        let alert = json!({
            "content": "", "embeds": [
                {
                    "type": "rich", "title": "TypeError in checkout",
                    "url": "https://sentry.example/1", "description": "x is undefined <@900>",
                    "fields": [{"name": "Status", "value": "Unresolved"}],
                    "footer": {"text": "SHOP-1"},
                },
                {"type": "link", "title": "Preview of another page"},
            ],
        });
        let text = "TypeError in checkout\nhttps://sentry.example/1\nx is undefined <@900>\n\
                    Status: Unresolved\nSHOP-1";
        let with = |extra: Value| {
            let mut data = event(alert.clone());
            if let (Some(data), Some(extra)) = (data.as_object_mut(), extra.as_object()) {
                data.extend(extra.clone());
            }
            data
        };
        let bot = json!({"author": {"id": "55", "bot": true}});
        let webhook = json!({"author": {"id": "56", "bot": true}, "webhook_id": "56"});
        // The answer to a command.
        let command = json!({
            "author": {"id": "55", "bot": true}, "webhook_id": "57", "application_id": "57",
            "type": 20,
        });

        let mut c = connection();
        c.config.users.extend(["55".to_owned(), "56".to_owned()]);
        for (bots, webhooks) in [(false, false), (true, false), (false, true)] {
            // Only the rules of the room itself count there.
            let mut own = c.config.rules.clone();
            own.read_bots = bots;
            own.read_webhooks = webhooks;
            c.config.overrides.insert(ROOM.to_owned(), own);
            let intake = Intake::new(&link, &c);
            for (extra, read, hook) in [
                (&bot, bots, false),
                (&command, bots, false),
                (&webhook, webhooks, true),
            ] {
                let heard = intake.incoming(&with(extra.clone())).await.expect("lookup");
                assert_eq!(heard.is_some(), read, "{extra}");
                if let Some(m) = heard {
                    assert_eq!((m.bot, m.webhook, m.edited), (!hook, hook, false));
                    assert_eq!(m.text, text);
                    assert!(!m.mentioned, "an embed mentions nobody");
                }
            }
            let elsewhere = with(json!({
                "author": {"id": "55", "bot": true}, "channel_id": "350",
            }));
            assert!(intake.incoming(&elsewhere).await.expect("lookup").is_none());
        }

        c.config.overrides.clear();
        c.config.rules.read_bots = true;
        c.config.rules.read_webhooks = true;
        let intake = Intake::new(&link, &c);
        mock.take();
        for ignored in [
            // This bot, also through a webhook of its own.
            json!({"author": {"id": BOT, "bot": true}}),
            json!({"author": {"id": "56"}, "webhook_id": "56", "application_id": BOT}),
            // Not listed.
            json!({"author": {"id": "58", "bot": true}}),
            json!({"author": {"id": "58"}, "webhook_id": "58"}),
            json!({"author": {"id": "55", "bot": true}, "channel_id": "500", "guild_id": null}),
            // Previews below a person's message are not that person's words.
            json!({}),
        ] {
            let heard = intake.incoming(&with(ignored.clone())).await;
            assert!(heard.expect("ignored").is_none(), "{ignored}");
        }
        assert!(mock.take().is_empty());
    }

    #[tokio::test]
    async fn components_are_read_as_their_text_like_embeds() {
        let (mock, api) = mock().await;
        let link = linked(&api).await;
        let mut c = connection();
        c.config.users.push("55".to_owned());
        let shown = |text: &str| {
            json!([
                {"type": 10, "content": text},
                {"type": 17, "components": [
                    {"type": 9, "components": [{"type": 10, "content": "x is undefined <@900>"}],
                     "accessory": {"type": 2, "style": 5, "label": "Open", "url": "https://a.example"}},
                    {"type": 14},
                    {"type": 12, "items": [{"media": {"url": "https://a.example/b"}, "description": "A graph"}]},
                    {"type": 24, "items": [{"label": "Trace", "components": [{"type": 10, "content": "main"}]}]},
                    {"type": 1, "components": [{"type": 2, "custom_id": "a", "label": "Resolve"}]},
                ]},
            ])
        };
        let message = |author: Value| {
            event(json!({
                "content": "", "embeds": [], "flags": COMPONENTS_V2, "author": author,
                "components": shown("## TypeError"),
            }))
        };
        let bot = message(json!({"id": "55", "bot": true}));
        let intake = Intake::new(&link, &c);
        assert!(intake.incoming(&bot).await.expect("rules").is_none());

        c.config.rules.read_bots = true;
        c.config.rules.read_edits = true;
        let intake = Intake::new(&link, &c);
        let heard = intake.incoming(&bot).await.expect("lookup");
        let heard = heard.expect("message");
        let rest = "x is undefined <@900>\nA graph\nTrace\nmain";
        assert_eq!(heard.text, format!("## TypeError\n{rest}"));
        assert!(heard.bot && !heard.mentioned);
        let person = message(json!({"id": USER}));
        assert!(intake.incoming(&person).await.expect("person").is_none());

        // An edit that leaves the components out is read again as a whole.
        let mut stored = bot.clone();
        stored["components"] = shown("## Resolved");
        mock.answer("GET /channels/100/messages/200", 200, stored);
        let mut part = bot;
        part["components"] = Value::Null;
        let edited = intake.edited(&part).await.expect("lookup").expect("edit");
        assert_eq!(edited.text, format!("## Resolved\n{rest}"));
    }

    #[tokio::test]
    async fn an_edit_is_read_once_and_only_where_rules_say_so() {
        let (mock, api) = mock().await;
        let link = linked(&api).await;
        let edit = |text: &str| event(json!({"content": text, "embeds": []}));
        let mut c = connection();
        let intake = Intake::new(&link, &c);
        assert!(intake.edited(&edit("new")).await.expect("off").is_none());
        assert!(mock.take().is_empty());

        c.config.rules.read_edits = true;
        let intake = Intake::new(&link, &c);
        let first = intake.incoming(&event(json!({}))).await.expect("lookup");
        assert!(!first.expect("message").edited);
        // Discord added a link preview.
        let preview = event(json!({"embeds": [{"type": "link", "title": "A page"}]}));
        assert!(intake.edited(&preview).await.expect("same").is_none());
        for text in ["new", "hello", ""] {
            let heard = intake.edited(&edit(text)).await.expect("lookup");
            let heard = heard.expect("changed");
            assert!(heard.edited);
            assert_eq!((heard.id.as_str(), heard.text.as_str()), ("200", text));
            assert!(intake.edited(&edit(text)).await.expect("same").is_none());
        }
        let mut stranger = edit("mine");
        stranger["author"]["id"] = json!("8");
        assert!(intake.edited(&stranger).await.expect("ignored").is_none());
    }

    #[tokio::test]
    async fn a_partial_edit_is_fetched_as_a_whole() {
        let (mock, api) = mock().await;
        let link = linked(&api).await;
        let mut c = connection();
        c.config.rules.read_edits = true;
        c.config.rules.read_webhooks = true;
        c.config.users.push("56".to_owned());
        let message = "GET /channels/300/messages/200";
        let stored = |author: Value, title: &str| {
            json!({
                "id": "200", "channel_id": "300", "type": 0, "content": "", "author": author,
                "webhook_id": author["id"], "embeds": [{"type": "rich", "title": title}],
                "mentions": [], "mention_roles": [],
            })
        };
        let hook = json!({"id": "56", "bot": true});
        mock.answer(message, 200, stored(hook.clone(), "Resolved"));
        mock.answer(message, 200, stored(json!({"id": "58"}), "Not listed"));
        mock.answer(message, 200, stored(hook, "Someone else's"));
        let part = json!({"id": "200", "channel_id": "300", "guild_id": "1", "embeds": []});

        let intake = Intake::new(&link, &c);
        let heard = intake.edited(&part).await.expect("lookup").expect("edit");
        assert_eq!((heard.room.as_str(), heard.sender.as_str()), (ROOM, "56"));
        assert_eq!(heard.text, "Resolved");
        assert!(heard.webhook && heard.edited && !heard.dm);
        assert_eq!(mock.names(), ["GET /channels/300", message]);

        assert!(intake.edited(&part).await.expect("lookup").is_none());
        let mut other = part.clone();
        other["author"] = json!({"id": "7"});
        assert_eq!(
            intake.edited(&other).await.err(),
            Some(Fault::Unavailable),
            "not the author the event names"
        );
        mock.take();

        // Nothing to fetch: a pin, and a room that is not allowed.
        let pin = json!({"id": "200", "channel_id": "300", "guild_id": "1", "pinned": true});
        assert!(intake.edited(&pin).await.expect("pin").is_none());
        let mut elsewhere = part.clone();
        elsewhere["channel_id"] = json!("301");
        assert!(intake.edited(&elsewhere).await.expect("room").is_none());
        assert_eq!(mock.names(), ["GET /channels/301"]);

        // Without a server ID it is still no direct message.
        let mut unplaced = part;
        unplaced["guild_id"] = Value::Null;
        let refused = intake.edited(&unplaced).await;
        assert_eq!(refused.err(), Some(Fault::Unavailable));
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

        let direct =
            json!({"op": "reply", "channel": "500", "message": "201", "text": "a", "dm": true});
        assert_eq!(run(&api, direct).await, Ok("402".to_owned()));
        mock.take();

        for (op, fault) in [
            // Not a named room, a thread of another one, or no thread.
            (json!({"channel": "101"}), Fault::Forbidden),
            (json!({"channel": "300"}), Fault::Forbidden),
            (json!({"channel": ROOM, "thread": "301"}), Fault::Forbidden),
            (json!({"channel": ROOM, "thread": "101"}), Fault::Forbidden),
            (json!({"channel": "101", "thread": "301"}), Fault::Forbidden),
            // The direct message of a stranger, one with a thread, and a
            // room that is none.
            (json!({"channel": "501", "dm": true}), Fault::Forbidden),
            (
                json!({"channel": "500", "thread": "300", "dm": true}),
                Fault::Forbidden,
            ),
            (json!({"channel": ROOM, "dm": true}), Fault::Forbidden),
            // Direct messages are only answered.
            (json!({"channel": "500"}), Fault::Forbidden),
            (
                json!({"channel": "500", "op": "send", "dm": true}),
                Fault::Forbidden,
            ),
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
    async fn an_open_connection_writes_to_rooms_that_are_not_excluded() {
        let (mock, api) = mock().await;
        mock.answer(
            "GET /channels/302",
            200,
            json!({"id": "302", "type": 11, "parent_id": ROOM}),
        );
        for channel in [ROOM, "300", "501"] {
            let post = format!("POST /channels/{channel}/messages");
            mock.answer(&post, 200, json!({"id": "400"}));
        }
        let c = open();
        let run = async |target: Value| {
            let mut op = json!({"op": "reply", "message": "201", "text": "a"});
            if let (Some(op), Some(target)) = (op.as_object_mut(), target.as_object()) {
                op.extend(target.clone());
            }
            run_as(&c, &api, op).await
        };
        for target in [
            json!({"channel": ROOM}),
            json!({"channel": ROOM, "thread": "300"}),
            json!({"channel": "501", "dm": true}),
        ] {
            assert_eq!(run(target.clone()).await, Ok("400".to_owned()), "{target}");
        }
        mock.take();
        mock.answer(
            "GET /channels/502",
            200,
            json!({"id": "502", "type": 1, "recipients": [{"id": "9"}]}),
        );
        for target in [
            json!({"channel": "101"}),
            json!({"channel": "101", "thread": "301"}),
            json!({"channel": ROOM, "thread": "301"}),
            json!({"channel": ROOM, "thread": "302"}),
            // A thread or a direct message passed off as a room, also with
            // the thread of the message answered.
            json!({"channel": "301"}),
            json!({"channel": "301", "thread": "201"}),
            json!({"channel": "501"}),
            json!({"channel": "501", "thread": "201"}),
            // The direct message of an excluded user.
            json!({"channel": "502", "dm": true}),
        ] {
            let refused = run(target.clone()).await;
            assert_eq!(refused, Err(Fault::Forbidden), "{target}");
        }
        assert!(mock.names().iter().all(|call| call.starts_with("GET ")));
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
            [
                "GET /channels/100",
                start,
                "GET /channels/201",
                "GET /channels/201"
            ]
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
    async fn a_thread_is_prepared_before_there_is_an_answer() {
        let (mock, api) = mock().await;
        let start = "POST /channels/100/messages/201/threads";
        let prepare = async |c: &Connection, room: &str, message: &str| {
            let s = secrets();
            let prepared = prepare(c, &s, room, message, "<@900> help\nme");
            TEST_API.scope(api.clone(), prepared).await
        };
        let c = connection();
        let thread = json!({"id": "201", "type": 11, "parent_id": ROOM});
        mock.answer(start, 201, thread.clone());
        mock.answer(start, 429, Value::Null);
        assert_eq!(prepare(&c, ROOM, "201").await, Ok(()));
        assert_eq!(
            mock.take(),
            [
                ("GET /channels/100".to_owned(), Value::Null),
                (start.to_owned(), json!({"name": "help"})),
            ]
        );

        // Another bot is just starting it.
        mock.answer("GET /channels/201", 404, Value::Null);
        mock.answer("GET /channels/201", 200, thread);
        assert_eq!(prepare(&c, ROOM, "201").await, Ok(()));
        mock.take();

        // Not created, and what has the ID is a thread of another room.
        let other = "POST /channels/100/messages/301/threads";
        mock.answer(other, 403, Value::Null);
        assert_eq!(
            prepare(&c, ROOM, "301").await,
            Err(Fault::Unauthorized),
            "a thread of another room"
        );
        assert_eq!(
            mock.names(),
            ["GET /channels/100", other, "GET /channels/301"]
        );

        for (c, room, message, fault) in [
            (&c, "101", "201", Fault::Forbidden),
            (&c, ROOM, "../201", Fault::Invalid),
            (&open(), ROOM, "302", Fault::Forbidden),
            (&open(), "300", "201", Fault::Forbidden),
            (&open(), "501", "201", Fault::Forbidden),
        ] {
            assert_eq!(prepare(c, room, message).await, Err(fault), "{room}");
        }
        assert!(mock.names().iter().all(|call| call.starts_with("GET ")));
    }

    #[tokio::test]
    async fn a_prepared_reply_only_uses_the_verified_thread() {
        let (mock, api) = mock().await;
        let c = connection();
        let reply = async |thread: &str| {
            let op = Operation {
                op: "reply".to_owned(),
                channel: ROOM.to_owned(),
                message: thread.to_owned(),
                thread: Some(thread.to_owned()),
                text: "a".to_owned(),
                prepared: true,
                ..Operation::default()
            };
            TEST_API
                .scope(api.clone(), execute(&c, &secrets(), &op))
                .await
        };
        mock.answer("POST /channels/300/messages", 200, json!({"id": "400"}));
        assert_eq!(reply("300").await, Ok("400".to_owned()));
        let calls = mock.take();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "GET /channels/300");
        assert_eq!(calls[1].0, "POST /channels/300/messages");
        assert!(calls[1].1["message_reference"].is_null());

        // Of another room, or deleted since: nothing is started or posted.
        assert_eq!(reply("301").await, Err(Fault::Forbidden));
        assert_eq!(reply("201").await, Err(Fault::Unavailable));
        assert_eq!(mock.names(), ["GET /channels/301", "GET /channels/201"]);
    }

    #[test]
    fn a_thread_is_named_after_its_message_without_markup_or_secrets() {
        let secret = format!("ghp_{}", "a1B2".repeat(9));
        for (text, name) in [
            ("<@900> Is it  down?\nmore", "Is it down?"),
            ("<@!900>\n\n <@&70> in <#100> <a:wave:12> now", "in now"),
            ("a < b and <b> <@900", "a < b and <b> <@900"),
            ("he\u{200b}llo\u{202e}", "hello"),
            ("#[42:A%25%5B%5D%40%23] next", "#A%[]@# next"),
            ("#[42:%23%5B7:안쪽%5D]", "##[7:안쪽]"),
            ("#[042:literal]", "#[042:literal]"),
            ("", UNTITLED),
            ("<@900> <:ok:12> \u{200b}", UNTITLED),
            ("the password is changed", UNTITLED),
            (format!("use {secret}").as_str(), UNTITLED),
            (format!("deploy this\n{secret}").as_str(), UNTITLED),
            (
                format!("use ghp_\u{200b}{}", &secret[4..]).as_str(),
                UNTITLED,
            ),
        ] {
            assert_eq!(subject(text), name, "{text}");
        }
        assert_eq!(subject(&"가".repeat(200)), "가".repeat(MAX_TITLE_CHARS));
        // An explicitly named tool action is not an engine-generated title.
        assert_eq!(title("#[42:제목]"), "#[42:제목]");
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
            (json!({"channel": "500", "dm": true}), "500"),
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
            json!({"channel": "501", "dm": true}),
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
    fn a_late_session_drop_cannot_restore_a_stopped_connections_replay() {
        let c = connection();
        let sessions = Sessions::default();
        let mut kept = Kept::take(&sessions, &c);
        kept.session = Some(Session {
            id: "ended".into(),
            url: GATEWAY.into(),
            seq: Some(7),
            user: BOT.into(),
        });
        sessions.forget(&c.id);
        let replacement = Kept::take(&sessions, &c);
        drop(kept);
        drop(replacement);
        assert!(Kept::take(&sessions, &c).session.is_none());
    }
    #[test]
    fn a_session_survives_policy_edits_until_the_connection_stops() {
        let mut c = connection();
        c.id = "e".repeat(32);
        let sessions = Sessions::default();
        let mut kept = Kept::take(&sessions, &c);
        assert!(kept.session.is_none());
        kept.session = Some(Session {
            id: "session-1".into(),
            url: GATEWAY.into(),
            seq: Some(3),
            user: BOT.into(),
        });
        drop(kept);
        for revision in [1, 2, 4, 20] {
            c.revision = revision;
            let kept = Kept::take(&sessions, &c);
            assert_eq!(
                kept.session.as_ref().and_then(|session| session.seq),
                Some(3)
            );
        }
        sessions.forget(&c.id);
        assert!(Kept::take(&sessions, &c).session.is_none());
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
