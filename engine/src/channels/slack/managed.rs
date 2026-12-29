//! Slack side of a managed connection ([`Connection`]): identifies the bot,
//! runs one Socket Mode session, and performs one Web API operation.
//!
//! Only events Slack authorized for this very bot reach the runtime: an
//! app-level token of another app, or events subscribed for a user, deliver
//! nothing. The app needs the bot events `message.channels`,
//! `message.groups`, and `message.im` as far as it should read them;
//! `app_mention` alone delivers mentions only. With `agent_session_stopped`
//! Slack shows a stop button on an answer in progress, which goes to
//! [`stop`] and is never a message.
//!
//! Besides what people write, that is what apps and webhooks post in
//! channels, marked as such for the policy to judge, and edits of either.
//! Nothing this connection's own app posts or edits is ever taken, nor
//! Slackbot, nor an app in a direct message.

pub(crate) mod agent;
mod directory;
mod history;

pub(crate) use directory::directory;
pub(crate) use history::history;
pub(super) use history::shared;

use serde_json::{Value, json};

use super::{
    Api, Link, bounded, channel, object, ok, plain, reaction, say, stop, timestamp, token,
    unescape, update,
};
use crate::Fault;
use crate::channels::commands::Operation;
use crate::channels::policy::Incoming;
use crate::channels::registry::{Connection, Secrets};
use crate::channels::runtime;
use crate::http::AppState;

/// The built-in Slackbot; its messages carry no `bot_id`.
const SLACKBOT: &str = "USLACKBOT";
/// Slack's own "Incoming WebHooks" app, behind webhooks set up without an
/// app of one's own.
const WEBHOOKS: &str = "A0F7XDUAZ";
/// Shown while an answer is written: after the app's name as the status of
/// a thread, elsewhere as a message of its own, the draft.
const TYPING: &str = "입력 중…";

#[cfg(not(test))]
fn api() -> Result<Api, Fault> {
    static CLIENT: std::sync::LazyLock<Option<reqwest::Client>> =
        std::sync::LazyLock::new(|| crate::outbound::client().ok());
    Api::new(CLIENT.clone().ok_or(Fault::Unavailable)?)
}

/// Unit tests reach only the loopback mock they name, never Slack.
#[cfg(test)]
fn api() -> Result<Api, Fault> {
    Ok(Api {
        client: crate::outbound::client()?,
        url: super::TEST_API
            .try_with(Clone::clone)
            .ok()
            .or_else(crate::channels::testing::Loopback::slack)
            .ok_or(Fault::Unavailable)?,
        idle: std::time::Duration::from_millis(200),
    })
}

/// The user ID of the bot `s.token` belongs to, once Slack accepted both
/// tokens. Anything but a bot token (`xoxb-`) with an app-level token
/// (`xapp-`), or a token Slack rejects, is `Invalid`; an app-level token
/// without `connections:write` is `Forbidden`.
pub(crate) async fn validate(s: &Secrets) -> Result<String, Fault> {
    let kind = |value: &str, prefix: &str| {
        token(value) && value.strip_prefix(prefix).is_some_and(|v| !v.is_empty())
    };
    if !kind(&s.token, "xoxb-") || !kind(&s.app_token, "xapp-") {
        return Err(Fault::Invalid);
    }
    // A rejected token is wrong input, not an unauthenticated caller.
    let rejected = |fault| match fault {
        Fault::Unauthorized => Fault::Invalid,
        fault => fault,
    };
    let api = api()?;
    let (identity, _) = bot(&api, &s.token).await.map_err(rejected)?;
    api.ticket(&s.app_token).await.map_err(rejected)?;
    Ok(identity)
}

/// The user ID and the bot ID of the bot `token` belongs to; `Invalid` for a
/// token of a person.
async fn bot(api: &Api, token: &str) -> Result<(String, String), Fault> {
    let me = api.call(token, "auth.test", None).await?;
    let bot = string(&me, "bot_id").ok_or(Fault::Invalid)?;
    let user = string(&me, "user_id")
        .filter(|id| object(id, b"UW"))
        .ok_or(Fault::Unavailable)?;
    Ok((user.to_owned(), bot.to_owned()))
}

/// Runs one Socket Mode session: `Ok` when Slack asks to reconnect.
pub(crate) async fn listen(state: &AppState, c: &Connection, s: &Secrets) -> Result<(), Fault> {
    let api = api()?;
    // The bot's own posts may name only its bot ID, so without it nothing
    // may be read.
    let (user, own) = bot(&api, &s.token).await?;
    if user != c.identity {
        return Err(Fault::Forbidden);
    }
    let mut link = api.open(&s.app_token).await?;
    let result = session(
        &mut link,
        c,
        &own,
        || runtime::connected(state, &c.id),
        |stop| {
            stop::received(
                &state.channels,
                c,
                stop.room,
                stop.thread,
                stop.user,
                stop.at,
            )
        },
        |message| runtime::accept(state, c, message),
    )
    .await;
    link.close().await;
    result
}

/// Acknowledges each envelope only after `accept` took its message, so Slack
/// delivers an unaccepted one again.
async fn session<F: Future<Output = Result<(), Fault>>>(
    link: &mut Link,
    c: &Connection,
    own: &str,
    connected: impl FnOnce(),
    stopped: impl Fn(Stop<'_>),
    accept: impl Fn(Incoming) -> F,
) -> Result<(), Fault> {
    link.hello().await?;
    connected();
    while let Some(envelope) = link.next().await? {
        if let Some(message) = incoming(&envelope, c, own) {
            accept(message).await?;
        } else if let Some(stop) = stop(&envelope, c) {
            stopped(stop);
        }
        link.ack(&envelope).await?;
    }
    Ok(())
}

fn string<'a>(value: &'a Value, name: &str) -> Option<&'a str> {
    value.get(name).and_then(Value::as_str)
}

/// Both old private channels and group direct messages can be `G…` groups.
/// Require Slack to rule out both kinds of direct message explicitly.
fn channel_id(conversation: &Value) -> Option<&str> {
    if conversation.get("is_im") != Some(&Value::Bool(false))
        || conversation.get("is_mpim") != Some(&Value::Bool(false))
    {
        return None;
    }
    string(conversation, "id").filter(|id| channel(id))
}

fn list<'a>(value: &'a Value, name: &str) -> &'a [Value] {
    value
        .get(name)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

/// The payload and the event of `envelope`, if Slack authorized it for the
/// bot `identity`.
fn callback<'a>(envelope: &'a Value, identity: &str) -> Option<(&'a Value, &'a Value)> {
    let payload = envelope.get("payload")?;
    let authorized = |entry: &Value| {
        entry.get("is_bot") == Some(&Value::Bool(true))
            && string(entry, "user_id") == Some(identity)
    };
    (string(envelope, "type") == Some("events_api")
        && string(payload, "type") == Some("event_callback")
        && list(payload, "authorizations").iter().any(authorized))
    .then_some((payload, payload.get("event")?))
}

/// The stop button of the answer in `thread`, pressed by `user`.
struct Stop<'a> {
    room: &'a str,
    thread: &'a str,
    user: &'a str,
    /// The timestamp of the event.
    at: &'a str,
}

/// The stop that `envelope` carries for the bot of `c`, if any, from someone
/// who may write to it there.
fn stop<'a>(envelope: &'a Value, c: &Connection) -> Option<Stop<'a>> {
    let (_, event) = callback(envelope, &c.identity)?;
    if string(event, "type") != Some("agent_session_stopped") {
        return None;
    }
    let room = string(event, "channel")?;
    let user = string(event, "user").filter(|user| object(user, b"UW"))?;
    let dm = room.starts_with('D');
    if !reaches(c, room, dm) || !c.config.allows_user(user, &[], dm) {
        return None;
    }
    Some(Stop {
        room,
        thread: string(event, "thread_ts").filter(|ts| timestamp(ts))?,
        user,
        at: string(event, "event_ts").filter(|ts| timestamp(ts))?,
    })
}

/// Who wrote a message.
struct Author<'a> {
    /// The user ID, also of an app that has one, else the bot ID.
    id: &'a str,
    bot_id: Option<&'a str>,
    app: Option<&'a str>,
    /// Posted by an app: whatever names a bot, also under a person's name.
    posted: bool,
    /// Slack marks only webhooks without an app of their own; those of an
    /// app look like its other posts.
    webhook: bool,
}

/// The author of `message`, if people or apps wrote it: never of joins,
/// deletions, and the like.
fn author(message: &Value) -> Option<Author<'_>> {
    let field = |name: &str| string(message, name);
    let set = |name: &str| message.get(name).is_some_and(|value| !value.is_null());
    let subtype = field("subtype");
    if !matches!(
        subtype,
        None | Some("bot_message" | "file_share" | "thread_broadcast")
    ) {
        return None;
    }
    let profile = |name: &str| message.get("bot_profile").and_then(|p| string(p, name));
    let bot_id = field("bot_id").or_else(|| profile("id"));
    let app = field("app_id").or_else(|| profile("app_id"));
    let posted = set("bot_id") || set("bot_profile") || subtype == Some("bot_message");
    let user = field("user").filter(|user| !user.is_empty());
    let id = match user {
        Some(user) => Some(user).filter(|user| object(user, b"UW")),
        None => bot_id.filter(|id| posted && object(id, b"B")),
    }?;
    let webhook = posted
        && app.map_or(user.is_none() && subtype == Some("bot_message"), |app| {
            app == WEBHOOKS
        });
    Some(Author {
        id,
        bot_id,
        app,
        posted,
        webhook,
    })
}

/// The text of `message`, whose author [`author`] tells.
fn content(message: &Value, posted: bool) -> Option<String> {
    content_and_trigger_bytes(message, posted).0
}

fn content_and_trigger_bytes(message: &Value, posted: bool) -> (Option<String>, Option<usize>) {
    let text = if posted {
        alert(message)
    } else {
        string(message, "text").and_then(plain)
    };
    let files = list(message, "files");
    let metadata = files
        .iter()
        .take(10)
        .filter_map(|file| {
            let id = string(file, "id").filter(|id| object(id, b"F"))?;
            let name: String = string(file, "name")
                .unwrap_or("file")
                .chars()
                .filter(|ch| !ch.is_control())
                .take(128)
                .collect();
            let size = file.get("size").and_then(Value::as_u64).unwrap_or(0);
            Some(format!("[file: {name}; id: {id}; size: {size} bytes]"))
        })
        .collect::<Vec<_>>()
        .join("\n");
    let trigger_bytes = (!metadata.is_empty()).then(|| text.as_ref().map_or(0, String::len));
    let text = match (text, metadata.is_empty()) {
        (Some(text), true) => Some(text),
        (Some(text), false) => bounded(&format!("{text}\n{metadata}")),
        (None, false) => bounded(&metadata),
        (None, true) => None,
    };
    (text, trigger_bytes)
}

/// The message or edit that `envelope` carries for the bot of `c`, whose bot
/// ID is `own`, if any: never anything this app posted.
///
/// An edit has the ID, place, and sender of the message it changes. One that
/// leaves the text as it was, like a link preview or a reply count, is none.
fn incoming(envelope: &Value, c: &Connection, own: &str) -> Option<Incoming> {
    let identity = c.identity.as_str();
    let (payload, event) = callback(envelope, identity)?;
    // A mention arrives as both types with one `ts`; the runtime keeps one.
    let kind = string(event, "type").filter(|kind| matches!(*kind, "message" | "app_mention"))?;
    let edited = kind == "message" && string(event, "subtype") == Some("message_changed");
    let message = if edited { event.get("message")? } else { event };
    let field = |name: &str| string(message, name);
    if !edited && message.get("edited").is_some_and(|edit| !edit.is_null()) {
        return None;
    }
    let Author {
        id: sender,
        bot_id,
        app,
        posted,
        webhook,
    } = author(message)?;
    if sender == identity
        || sender == SLACKBOT
        || bot_id == Some(own)
        || (posted && app.is_some() && app == string(payload, "api_app_id"))
    {
        return None;
    }

    let room = string(event, "channel").filter(|room| object(room, b"CDG"))?;
    let dm = room.starts_with('D');
    // The policy sees only the sender, but an app may be blocked by either
    // of its IDs.
    let config = &c.config;
    if posted
        && (dm || config.all_users && bot_id.is_some_and(|id| !config.allows_user(id, &[], false)))
    {
        return None;
    }
    let id = field("ts").filter(|ts| timestamp(ts))?;
    let thread = match field("thread_ts") {
        Some(thread) if !timestamp(thread) => return None,
        thread => thread.filter(|thread| *thread != id),
    };
    let parent =
        field("parent_user_id").or_else(|| message.get("root").and_then(|r| string(r, "user")));
    let (text, trigger_bytes) = content_and_trigger_bytes(message, posted);
    let text = text?;
    if edited
        && event
            .get("previous_message")
            .and_then(|before| content(before, posted))
            .is_some_and(|before| before == text)
    {
        return None;
    }
    let (mentioned, other_mention) = mentions(field("text").unwrap_or_default(), identity);
    // In a channel shared with another organization, only `user_team` is
    // surely the sender's workspace and not this bot's.
    let local = payload.get("is_ext_shared_channel") != Some(&Value::Bool(true));
    let team = [
        field("user_team"),
        field("team").filter(|_| local),
        string(payload, "team_id").filter(|_| local),
    ]
    .into_iter()
    .flatten()
    .find(|team| !posted && object(team, b"T"));
    Some(Incoming {
        id: id.to_owned(),
        room: room.to_owned(),
        thread: thread.map(str::to_owned),
        sender: sender.to_owned(),
        sender_name: None,
        team: team.map(str::to_owned),
        roles: Vec::new(),
        text,
        trigger_bytes,
        dm,
        mentioned,
        replied: thread.is_some() && parent == Some(identity),
        other_mention,
        bot: posted && !webhook,
        webhook,
        edited,
    })
}

/// The text of what an app posted, [`bounded`]: alerts keep most of theirs
/// in blocks and attachments, and `text` is often a short form of it. What a
/// person's message shows there comes from elsewhere, like a link preview,
/// and is not taken for their words.
fn alert(message: &Value) -> Option<String> {
    let mut parts = Vec::new();
    add(&mut parts, string(message, "text"));
    blocks(&mut parts, message);
    for attachment in list(message, "attachments") {
        let before = parts.len();
        for name in ["pretext", "author_name", "title", "title_link", "text"] {
            add(&mut parts, string(attachment, name));
        }
        for field in list(attachment, "fields") {
            match (string(field, "title"), string(field, "value")) {
                (Some(title), Some(value)) if !title.is_empty() => {
                    add(&mut parts, Some(&format!("{title}: {value}")));
                }
                (_, value) => add(&mut parts, value),
            }
        }
        blocks(&mut parts, attachment);
        add(&mut parts, string(attachment, "footer"));
        if parts.len() == before {
            add(&mut parts, string(attachment, "fallback"));
        }
    }
    bounded(&parts.join("\n"))
}

/// Adds still escaped text as [`push`] does.
fn add(parts: &mut Vec<String>, raw: Option<&str>) {
    if let Some(raw) = raw {
        push(parts, unescape(raw.trim()));
    }
}

/// Adds `part`, unless it is blank or there already.
fn push(parts: &mut Vec<String>, part: String) {
    if !part.trim().is_empty() && !parts.contains(&part) {
        parts.push(part);
    }
}

/// Adds the readable text of `holder`'s blocks: no buttons, menus, images.
fn blocks(parts: &mut Vec<String>, holder: &Value) {
    for block in list(holder, "blocks") {
        match string(block, "type") {
            Some("header" | "section" | "context" | "markdown") => {
                let texts = block
                    .get("text")
                    .into_iter()
                    .chain(list(block, "fields"))
                    .chain(list(block, "elements"));
                for text in texts {
                    // A text object, or the plain string of a `markdown` block.
                    add(parts, text.as_str().or_else(|| string(text, "text")));
                }
            }
            Some("rich_text") => {
                let mut text = String::new();
                rich(&mut text, block);
                text.truncate(text.trim_end().len());
                push(parts, text);
            }
            _ => {}
        }
    }
}

/// Appends the text of a rich text element, which Slack does not escape,
/// with one line for each section, list item, quote, or code block.
fn rich(out: &mut String, node: &Value) {
    let field = |name: &str| string(node, name).unwrap_or_default();
    match field("type") {
        "text" => out.push_str(field("text")),
        "link" => {
            let (text, url) = (field("text"), field("url"));
            out.push_str(text);
            if text.is_empty() {
                out.push_str(url);
            } else if text != url {
                out.extend([" (", url, ")"]);
            }
        }
        "user" => out.extend(["<@", field("user_id"), ">"]),
        "usergroup" => out.extend(["<!subteam^", field("usergroup_id"), ">"]),
        "channel" => out.extend(["<#", field("channel_id"), ">"]),
        "broadcast" => out.extend(["<!", field("range"), ">"]),
        "emoji" => out.extend([":", field("name"), ":"]),
        _ => {
            for element in list(node, "elements") {
                rich(out, element);
            }
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
        }
    }
}

/// Whether still escaped text mentions `identity`, and whether it mentions
/// another user or a user group. A `<` people typed arrives as `&lt;`, so
/// only real mentions match.
fn mentions(raw: &str, identity: &str) -> (bool, bool) {
    let (mut me, mut other) = (false, false);
    for (tag, _) in raw
        .split('<')
        .skip(1)
        .filter_map(|rest| rest.split_once('>'))
    {
        let target = tag.split_once('|').map_or(tag, |(target, _)| target);
        match target.strip_prefix('@') {
            Some(user) if user == identity => me = true,
            Some(_) => other = true,
            None => other |= target.starts_with("!subteam^"),
        }
    }
    (me, other)
}

/// Whether `c` allows the channel `room` or, with `dm`, direct messages and
/// `room` is one.
fn reaches(c: &Connection, room: &str, dm: bool) -> bool {
    if dm {
        c.config.rules.dm && object(room, b"D")
    } else {
        channel(room) && c.config.allows_room(room)
    }
}

/// Performs `op` once: the message ID for `send`, `reply`, and the draft it
/// posts or finishes, else a fixed text. A channel the connection does not
/// allow, and a direct message while those are off or for anything but the
/// answer to one, is `Forbidden`; a malformed or unknown operation is
/// `Invalid`. Neither sends anything.
///
/// Only `Unavailable` and `Limited` leave open whether Slack did it.
/// `finish_draft` is also `Invalid`, with the draft unchanged, for an answer
/// only a new message can show: one to broadcast from its thread, or text
/// [`update`] refuses. `discard_draft` succeeds only once the draft is gone.
pub(crate) async fn execute(c: &Connection, s: &Secrets, op: &Operation) -> Result<String, Fault> {
    let room = op.channel.as_str();
    let rules = c.config.rules_for(room);
    if (op.dm && op.op == "send") || !reaches(c, room, op.dm) {
        return Err(Fault::Forbidden);
    }
    if op.thread.as_deref().is_some_and(|ts| !timestamp(ts)) {
        return Err(Fault::Invalid);
    }
    let names_message = matches!(op.op.as_str(), "reply" | "finish_draft" | "discard_draft");
    if names_message && !timestamp(&op.message) {
        return Err(Fault::Invalid);
    }
    let (method, body, done) = match op.op.as_str() {
        "send" | "reply" | "draft" => {
            let reply = op.op == "reply";
            let text = if op.op == "draft" { TYPING } else { &op.text };
            let mut body = say(room, text)?;
            if let Some(thread) = &op.thread {
                body["thread_ts"] = json!(thread);
                if reply && rules.broadcast {
                    body["reply_broadcast"] = json!(true);
                }
            }
            let posted = api()?
                .call(&s.token, "chat.postMessage", Some(&body))
                .await?;
            return posted
                .get("ts")
                .and_then(Value::as_str)
                .filter(|ts| timestamp(ts))
                .map(str::to_owned)
                .ok_or(Fault::Unavailable);
        }
        "finish_draft" => {
            if op.thread.is_some() && rules.broadcast {
                return Err(Fault::Invalid);
            }
            let body = update(room, &op.message, &op.text)?;
            ("chat.update", body, op.message.as_str())
        }
        "discard_draft" => {
            let body = json!({ "channel": room, "ts": op.message });
            let reply = api()?.post(&s.token, "chat.delete", Some(&body)).await?;
            if string(&reply, "error") != Some("message_not_found") {
                ok(&reply)?;
            }
            return Ok("discarded".to_owned());
        }
        "typing" | "stop_typing" => {
            let thread = op.thread.as_deref().ok_or(Fault::Invalid)?;
            let (status, done) = if op.op == "typing" {
                (TYPING, "typing")
            } else {
                ("", "stopped")
            };
            let body = json!({ "channel_id": room, "thread_ts": thread, "status": status });
            ("assistant.threads.setStatus", body, done)
        }
        "react" | "unreact" => {
            let body = reaction(room, &op.message, &op.emoji)?;
            if op.op == "react" {
                ("reactions.add", body, "reacted")
            } else {
                ("reactions.remove", body, "unreacted")
            }
        }
        _ => return Err(Fault::Invalid),
    };
    match api()?.call(&s.token, method, Some(&body)).await {
        Ok(_) => Ok(done.to_owned()),
        // Already there, or already gone.
        Err(Fault::Conflict) if op.op.ends_with("react") => Ok(done.to_owned()),
        Err(fault) => Err(fault),
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::future::ready;
    use std::sync::Arc;

    use croffle_proto::MAX_CHAT_TEXT_BYTES;

    use super::super::tests::{HELLO, Mock, REFRESH, ROOM, Step, opened, serve};
    use super::super::{MAX_SAY_CHARS, TEST_API};
    use super::*;
    use crate::guard;

    const ME: &str = "U0TESTBOT";
    /// The bot ID and the app ID of `ME`.
    const OWN: &str = "B0TESTBOT";
    const APP: &str = "A0TESTAPP";
    /// Another app, its bot, and that bot's user.
    const SENTRY_APP: &str = "A0SENTRY0";
    const SENTRY_BOT: &str = "B0SENTRY0";
    const SENTRY: &str = "U0SENTRY0";
    pub(super) const USER: &str = "U0TESTUSER";
    pub(super) const DM: &str = "D0TESTDM0";
    pub(super) const TS: &str = "1700000000.000200";
    pub(super) const PARENT: &str = "1700000000.000100";

    pub(super) fn secrets(token: &str, app_token: &str) -> Secrets {
        Secrets {
            token: token.into(),
            app_token: app_token.into(),
        }
    }

    pub(super) fn connection() -> Connection {
        Connection {
            id: "0".repeat(32),
            revision: 1,
            sponsor: 1,
            identity: ME.into(),
            generation: String::new(),
            config: serde_json::from_value(json!({
                "name": "test", "provider": "slack", "owner": 1, "enabled": true, "rooms": [ROOM],
            }))
            .expect("config"),
        }
    }

    fn operation(op: &str, channel: &str) -> Operation {
        let mut operation = Operation {
            op: op.into(),
            channel: channel.into(),
            dm: channel.starts_with('D'),
            ..Default::default()
        };
        if op != "send" {
            operation.message = TS.into();
        }
        if op.ends_with("react") {
            operation.emoji = ":eyes:".into();
        } else {
            operation.text = "<!channel> hi".into();
        }
        operation
    }

    /// A plain channel message with `changes` merged in.
    fn event(changes: Value) -> Value {
        let mut event = json!({
            "type": "message", "channel": ROOM, "user": USER, "ts": TS, "text": "hi",
        });
        for (key, value) in changes.as_object().expect("changes") {
            event[key] = value.clone();
        }
        event
    }

    fn envelope(id: &str, event: Value) -> Value {
        json!({
            "type": "events_api",
            "envelope_id": id,
            "payload": {
                "type": "event_callback",
                "api_app_id": APP,
                "event": event,
                "authorizations": [{ "team_id": "T0TESTTEAM", "user_id": ME, "is_bot": true }],
            },
        })
    }

    fn read(changes: Value) -> Option<Incoming> {
        read_as(&connection(), event(changes))
    }

    fn read_as(c: &Connection, event: Value) -> Option<Incoming> {
        incoming(&envelope("e", event), c, OWN)
    }

    /// A message of the Sentry app with `changes` merged in.
    fn posted(changes: Value) -> Value {
        let mut event = event(json!({
            "user": SENTRY, "bot_id": SENTRY_BOT, "app_id": SENTRY_APP,
            "bot_profile": { "id": SENTRY_BOT, "app_id": SENTRY_APP, "name": "Sentry" },
        }));
        for (key, value) in changes.as_object().expect("changes") {
            event[key] = value.clone();
        }
        event
    }

    /// The edit that makes `after` of `before`.
    fn edit(before: Value, mut after: Value) -> Value {
        after["edited"] = json!({ "user": after["user"], "ts": "1700000009.000000" });
        json!({
            "type": "message", "subtype": "message_changed", "hidden": true,
            "channel": ROOM, "ts": "1700000009.000100",
            "message": after, "previous_message": before,
        })
    }

    async fn run(
        mock_api: &super::super::Slack,
        op: &Operation,
        c: &Connection,
    ) -> Result<String, Fault> {
        TEST_API
            .scope(
                mock_api.api.url.clone(),
                execute(c, &secrets("xoxb-fake", "xapp-fake"), op),
            )
            .await
    }

    #[test]
    fn messages_keep_their_place_and_addressing() {
        let top = read(json!({ "text": "a &lt;b&gt; &amp;amp;" })).expect("message");
        assert_eq!(
            (top.id.as_str(), top.room.as_str(), top.sender.as_str()),
            (TS, ROOM, USER)
        );
        assert_eq!(top.text, "a <b> &amp;");
        assert_eq!(top.trigger_bytes, None);
        assert_eq!(top.thread, None);
        assert!(!top.dm && !top.mentioned && !top.replied && !top.other_mention);

        let reply = read(json!({ "thread_ts": PARENT, "parent_user_id": ME })).expect("reply");
        assert_eq!(reply.thread.as_deref(), Some(PARENT));
        assert!(reply.replied);
        let foreign = read(json!({ "thread_ts": PARENT, "parent_user_id": USER })).expect("reply");
        assert!(foreign.thread.is_some() && !foreign.replied);
        let broadcast = read(json!({
            "subtype": "thread_broadcast", "thread_ts": PARENT, "root": { "user": ME },
        }))
        .expect("broadcast");
        assert!(broadcast.replied);
        // A thread's own first message is not a reply in it.
        let parent = read(json!({ "thread_ts": TS, "parent_user_id": ME })).expect("parent");
        assert!(parent.thread.is_none() && !parent.replied);

        assert!(read(json!({ "channel": DM })).expect("direct message").dm);
        // A group direct message is a room of its own, not a direct message.
        let group = read(json!({ "channel": "G0TESTGROUP", "channel_type": "mpim" }));
        assert!(!group.expect("group").dm);
        let attachment = read(json!({
            "subtype": "file_share",
            "text": "",
            "files": [{ "id": "F0TEST000", "name": "report.txt", "size": 321 }],
        }))
        .expect("file-only message");
        assert!(attachment.text.contains("F0TEST000"));
        assert!(attachment.text.contains("report.txt"));
        assert!(attachment.text.contains("321 bytes"));
        assert_eq!(attachment.trigger_bytes, Some(0));
        let attachment_with_text = read(json!({
            "subtype": "file_share",
            "text": "review",
            "files": [{ "id": "F0TEST000", "name": "report.txt", "size": 321 }],
        }))
        .expect("human attachment with text");
        assert!(attachment_with_text.text.contains("report.txt"));
        assert_eq!(attachment_with_text.trigger_bytes, Some("review".len()));
        assert!(read(json!({ "type": "app_mention" })).is_some());
    }

    #[test]
    fn a_person_brings_their_own_workspace() {
        let team = |event: Value, payload: Value| {
            let mut envelope = envelope("e", event);
            for (key, value) in payload.as_object().expect("payload") {
                envelope["payload"][key] = value.clone();
            }
            incoming(&envelope, &connection(), OWN)
                .expect("message")
                .team
        };
        let here = json!({ "team_id": "T0TESTTEAM" });
        let shared = json!({ "team_id": "T0TESTTEAM", "is_ext_shared_channel": true });
        let both = json!({ "user_team": "T0OTHERTEAM", "team": "T0TESTTEAM" });
        for payload in [&here, &shared] {
            let team = team(event(both.clone()), payload.clone());
            assert_eq!(team.as_deref(), Some("T0OTHERTEAM"));
        }
        // Without it, those of a shared channel may be another workspace.
        let host = json!({ "team": "T0THIRDTEAM" });
        assert_eq!(
            team(event(host.clone()), here.clone()).as_deref(),
            Some("T0THIRDTEAM")
        );
        assert_eq!(team(event(host), shared.clone()), None);
        assert_eq!(
            team(event(json!({})), here.clone()).as_deref(),
            Some("T0TESTTEAM")
        );
        assert_eq!(team(event(json!({})), shared), None);
        assert_eq!(
            team(event(json!({ "user_team": "../T0" })), json!({})),
            None
        );
        // An app is nobody to show progress to.
        assert_eq!(team(posted(both), here), None);
    }

    /// A press of the stop button with `changes` merged in.
    fn pressed(changes: Value) -> Value {
        let mut event = json!({
            "type": "agent_session_stopped", "channel": ROOM, "user": USER,
            "thread_ts": PARENT, "event_ts": TS, "streaming_message_ts": [],
        });
        for (key, value) in changes.as_object().expect("changes") {
            event[key] = value.clone();
        }
        event
    }

    #[test]
    fn a_stop_counts_only_from_someone_let_in() {
        let mut c = connection();
        let taken = |c: &Connection, event: Value| {
            let envelope = envelope("e", event);
            assert!(incoming(&envelope, c, OWN).is_none());
            stop(&envelope, c)
                .map(|stop| [stop.room, stop.thread, stop.user, stop.at].map(str::to_owned))
        };
        assert_eq!(taken(&c, pressed(json!({}))), None);
        c.config.users = vec![USER.into()];
        assert_eq!(
            taken(&c, pressed(json!({}))),
            Some([ROOM, PARENT, USER, TS].map(str::to_owned))
        );
        for changes in [
            json!({ "user": "U0OTHER00" }),
            json!({ "user": null }),
            json!({ "channel": "C0OTHERROOM" }),
            json!({ "channel": DM }),
            json!({ "thread_ts": null }),
            json!({ "thread_ts": "then" }),
            json!({ "event_ts": "now" }),
            json!({ "type": "agent_session_title_changed" }),
        ] {
            assert_eq!(taken(&c, pressed(changes.clone())), None, "{changes}");
        }
        c.config.rules.dm = true;
        assert!(taken(&c, pressed(json!({ "channel": DM }))).is_some());

        let mut foreign = envelope("e", pressed(json!({})));
        foreign["payload"]["authorizations"][0]["user_id"] = json!("U0OTHER00");
        assert!(stop(&foreign, &c).is_none());
    }

    #[test]
    fn only_real_mentions_count() {
        for (text, expected) in [
            ("<@U0TESTBOT> hi", (true, false)),
            ("hi <@U0TESTBOT|bot>", (true, false)),
            ("<@U0TESTBOT> and <@U0OTHER00>", (true, true)),
            ("<!subteam^S0TESTTEAM|@team> hi", (false, true)),
            ("<!here> <#C0TESTROOM|room>", (false, false)),
            ("<https://example.com/@U0TESTBOT>", (false, false)),
            ("&lt;@U0TESTBOT&gt; @U0TESTBOT", (false, false)),
            ("<@U0TESTBOT2> hi", (false, true)),
            ("<@U0TESTBOT", (false, false)),
        ] {
            assert_eq!(mentions(text, ME), expected, "{text}");
        }
    }

    #[test]
    fn apps_and_webhooks_are_told_from_people() {
        let source = |event: Value| {
            let m = read_as(&connection(), event.clone()).unwrap_or_else(|| panic!("{event}"));
            (m.sender, m.bot, m.webhook)
        };
        let app = |sender: &str| (sender.to_owned(), true, false);
        let webhook = (SENTRY_BOT.to_owned(), false, true);
        assert_eq!(source(event(json!({}))), (USER.to_owned(), false, false));
        assert_eq!(source(posted(json!({}))), app(SENTRY));
        // An app's own webhook, and an app posting under a person's name.
        let nobody = json!({ "subtype": "bot_message", "user": null });
        assert_eq!(source(posted(nobody)), app(SENTRY_BOT));
        assert_eq!(source(posted(json!({ "user": USER }))), app(USER));

        let bare = json!({ "subtype": "bot_message", "user": null, "bot_id": SENTRY_BOT });
        assert_eq!(source(event(bare)), webhook);
        let custom = json!({
            "subtype": "bot_message", "user": null, "app_id": WEBHOOKS, "bot_profile": null,
        });
        assert_eq!(source(posted(custom)), webhook);

        let asked = read_as(
            &connection(),
            posted(json!({ "text": "<@U0TESTBOT> why?" })),
        );
        assert!(asked.expect("mention").mentioned);
        // Only a person can write directly.
        assert!(read_as(&connection(), posted(json!({ "channel": DM }))).is_none());
    }

    #[test]
    fn nothing_the_bot_itself_posts_comes_back() {
        let me = json!({ "user": ME, "bot_id": OWN, "app_id": APP, "text": TYPING });
        let own = [
            me.clone(),
            json!({ "user": ME }),
            json!({ "user": null, "bot_id": OWN, "subtype": "bot_message" }),
            json!({ "user": null, "bot_profile": { "id": OWN }, "subtype": "bot_message" }),
            // A webhook of the same app has a bot ID of its own.
            json!({ "user": null, "bot_id": SENTRY_BOT, "app_id": APP, "subtype": "bot_message" }),
        ];
        for changes in own {
            assert!(read(changes.clone()).is_none(), "{changes}");
            let mut after = event(changes.clone());
            after["text"] = json!("the answer");
            let edit = edit(event(changes.clone()), after);
            assert!(read_as(&connection(), edit).is_none(), "edit {changes}");
        }
        // Slack may leave the previous message out.
        let mut draft = edit(json!(null), event(me));
        draft
            .as_object_mut()
            .expect("event")
            .remove("previous_message");
        assert!(read_as(&connection(), draft).is_none());
    }

    #[test]
    fn an_app_is_blocked_by_either_id() {
        let mut c = connection();
        c.config.blocked_users = vec![SENTRY_BOT.into()];
        // Exceptions count only while everyone else is let in.
        assert!(read_as(&c, posted(json!({}))).is_some());
        c.config.all_users = true;
        assert!(read_as(&c, posted(json!({}))).is_none());
        assert!(read_as(&c, event(json!({}))).is_some());
    }

    #[test]
    fn an_alert_reads_as_its_blocks_and_attachments() {
        let alert = posted(json!({
            "text": "[shop] TypeError &amp; more",
            "blocks": [
                { "type": "header", "text": { "type": "plain_text", "text": "New issue" } },
                { "type": "rich_text", "elements": [
                    { "type": "rich_text_section", "elements": [
                        { "type": "text", "text": "x < 1 in " },
                        { "type": "link", "url": "https://sentry.example/1", "text": "SHOP-1" },
                    ] },
                    { "type": "rich_text_list", "elements": [
                        { "type": "rich_text_section", "elements": [
                            { "type": "text", "text": "seen by " },
                            { "type": "user", "user_id": USER },
                        ] },
                    ] },
                ] },
                { "type": "actions", "elements": [
                    { "type": "button", "text": { "type": "plain_text", "text": "Resolve" } },
                ] },
            ],
            "attachments": [
                {
                    "fallback": "[no preview available]",
                    "blocks": [
                        { "type": "section",
                          "text": { "type": "mrkdwn", "text": "[shop] TypeError &amp; more" },
                          "fields": [{ "type": "mrkdwn", "text": "*Level:* error" }] },
                        { "type": "context", "elements": [
                            { "type": "image", "image_url": "https://x.example", "alt_text": "x" },
                            { "type": "mrkdwn", "text": "State: Ongoing" },
                        ] },
                    ],
                },
                {
                    "title": "Old style", "title_link": "https://sentry.example/2",
                    "fields": [{ "title": "Users", "value": "3" }], "footer": "SHOP",
                },
                { "fallback": "only this" },
            ],
        }));
        let text = read_as(&connection(), alert.clone()).expect("alert").text;
        assert_eq!(
            text,
            "[shop] TypeError & more\nNew issue\n\
             x < 1 in SHOP-1 (https://sentry.example/1)\nseen by <@U0TESTUSER>\n\
             *Level:* error\nState: Ongoing\n\
             Old style\nhttps://sentry.example/2\nUsers: 3\nSHOP\nonly this"
        );

        // Neither text nor a preview is needed for one, and none of it is a
        // person's own words.
        let untitled = posted(json!({ "text": "", "attachments": [{ "text": "down" }] }));
        assert_eq!(
            read_as(&connection(), untitled).expect("alert").text,
            "down"
        );
        let shared = read(json!({ "attachments": alert["attachments"] }));
        assert_eq!(shared.expect("message").text, "hi");
    }

    #[test]
    fn an_edit_carries_the_original_message() {
        let state = |state: &str| {
            posted(json!({
                "text": "SHOP-1", "thread_ts": PARENT, "attachments": [{ "text": state }],
            }))
        };
        let m = read_as(&connection(), edit(state("Ongoing"), state("Resolved"))).expect("edit");
        assert!(m.edited && m.bot && !m.webhook);
        assert_eq!((m.id.as_str(), m.room.as_str()), (TS, ROOM));
        assert_eq!(
            (m.sender.as_str(), m.thread.as_deref()),
            (SENTRY, Some(PARENT))
        );
        assert_eq!(m.text, "SHOP-1\nResolved");

        let said = |text: &str| event(json!({ "text": text }));
        let m = read_as(&connection(), edit(said("hi"), said("bye"))).expect("edit");
        assert!(m.edited && !m.bot);
        assert_eq!((m.sender.as_str(), m.text.as_str()), (USER, "bye"));
        assert!(!read(json!({})).expect("message").edited);

        // A link preview changes nothing the person wrote.
        let mut previewed = said("hi");
        previewed["attachments"] = json!([{ "text": "preview" }]);
        assert!(read_as(&connection(), edit(said("hi"), previewed)).is_none());
        // What is left of a deleted message with replies.
        let deleted = event(json!({ "subtype": "tombstone", "user": SLACKBOT }));
        assert!(read_as(&connection(), edit(said("hi"), deleted)).is_none());
    }

    #[test]
    fn other_events_are_dropped() {
        for changes in [
            json!({ "type": "reaction_added" }),
            json!({ "subtype": "message_changed" }),
            json!({ "subtype": "message_deleted", "previous_message": event(json!({})) }),
            json!({ "subtype": "channel_join" }),
            json!({ "subtype": "bot_message", "user": null }),
            json!({ "bot_id": "B0/../X00", "user": null }),
            json!({ "type": "app_mention", "edited": { "user": USER, "ts": TS } }),
            json!({ "user": ME }),
            json!({ "user": SLACKBOT }),
            json!({ "user": null }),
            json!({ "channel": "C0/../X00" }),
            json!({ "ts": "now" }),
            json!({ "thread_ts": "then" }),
            json!({ "text": " \u{0} " }),
        ] {
            assert!(read(changes.clone()).is_none(), "{changes}");
        }
        for authorizations in [
            json!(null),
            json!([]),
            json!([{ "user_id": ME, "is_bot": false }]),
            json!([{ "user_id": "U0OTHER00", "is_bot": true }]),
        ] {
            let mut foreign = envelope("e", event(json!({})));
            foreign["payload"]["authorizations"] = authorizations.clone();
            assert!(
                incoming(&foreign, &connection(), OWN).is_none(),
                "{authorizations}"
            );
        }
        let mut command = envelope("e", event(json!({})));
        command["type"] = json!("slash_commands");
        assert!(incoming(&command, &connection(), OWN).is_none());
    }

    #[test]
    fn a_cut_never_hides_a_credential() {
        let long = "\u{e9} ".repeat(MAX_CHAT_TEXT_BYTES / 2);
        let cut = read(json!({ "text": long })).expect("long message");
        assert!(cut.text.len() <= MAX_CHAT_TEXT_BYTES && long.starts_with(&cut.text));

        let token = format!("ghp_{}", "a1".repeat(18));
        let split = format!("{}{token}", "b ".repeat(MAX_CHAT_TEXT_BYTES / 2 - 5));
        let withheld = read(json!({ "text": split })).expect("long message");
        assert_eq!(withheld.text, guard::WITHHELD);
    }

    async fn receive(mock: &Arc<Mock>, api: &Api, result: Result<(), Fault>) -> Result<(), Fault> {
        let mut link = api.open("xapp-fake").await?;
        let mut c = connection();
        c.config.users = vec![USER.into()];
        session(
            &mut link,
            &c,
            OWN,
            || mock.record("connected".into()),
            |stop| mock.record(format!("stop:{}:{}", stop.thread, stop.at)),
            |message| {
                mock.record(format!("accept:{}", message.text));
                ready(result)
            },
        )
        .await
    }

    #[tokio::test]
    async fn envelopes_are_acknowledged_only_once_accepted() {
        let steps = || {
            vec![
                Step::Send(HELLO.into()),
                Step::Send(envelope("e1", event(json!({ "bot_id": "B0TESTBOT" }))).to_string()),
                Step::Send(envelope("e2", event(json!({}))).to_string()),
                Step::Send(REFRESH.into()),
            ]
        };
        let (mock, slack) = serve(opened(), Value::Null, steps()).await;
        assert_eq!(receive(&mock, &slack.api, Ok(())).await, Ok(()));
        assert_eq!(
            mock.log(),
            ["connect", "connected", "ack:e1", "accept:hi", "ack:e2"]
        );

        let (mock, slack) = serve(opened(), Value::Null, steps()).await;
        let failed = Err(Fault::Unavailable);
        assert_eq!(receive(&mock, &slack.api, failed).await, failed);
        assert_eq!(mock.log(), ["connect", "connected", "ack:e1", "accept:hi"]);
    }

    #[tokio::test]
    async fn a_stop_is_no_message_and_is_acknowledged() {
        let steps = vec![
            Step::Send(HELLO.into()),
            Step::Send(envelope("e1", pressed(json!({}))).to_string()),
            Step::Send(envelope("e2", pressed(json!({ "user": "U0OTHER00" }))).to_string()),
            Step::Send(REFRESH.into()),
        ];
        let (mock, slack) = serve(opened(), Value::Null, steps).await;
        // Nothing would be acknowledged if either were taken for a message.
        let failed = Err(Fault::Unavailable);
        assert_eq!(receive(&mock, &slack.api, failed).await, Ok(()));
        let stop = format!("stop:{PARENT}:{TS}");
        assert_eq!(
            mock.log(),
            ["connect", "connected", &stop, "ack:e1", "ack:e2"]
        );
    }

    /// Slack reports the click on a link button, too.
    #[tokio::test]
    async fn a_click_is_acknowledged_and_starts_nothing() {
        let click = json!({
            "type": "interactive", "envelope_id": "e1", "accepts_response_payload": true,
            "payload": {
                "type": "block_actions", "api_app_id": APP, "user": { "id": USER },
                "channel": { "id": ROOM }, "message": { "ts": TS, "thread_ts": PARENT },
                "actions": [{ "type": "button", "url": "https://example.com/", "action_ts": TS }],
            },
        });
        let steps = vec![
            Step::Send(HELLO.into()),
            Step::Send(click.to_string()),
            Step::Send(REFRESH.into()),
        ];
        let (mock, slack) = serve(opened(), Value::Null, steps).await;
        assert_eq!(receive(&mock, &slack.api, Ok(())).await, Ok(()));
        assert_eq!(mock.log(), ["connect", "connected", "ack:e1"]);
    }

    #[tokio::test]
    async fn a_session_without_hello_never_counts_as_connected() {
        let early = Step::Send(envelope("e1", event(json!({}))).to_string());
        let (mock, slack) = serve(opened(), Value::Null, vec![early]).await;
        assert_eq!(
            receive(&mock, &slack.api, Ok(())).await,
            Err(Fault::Unavailable)
        );
        assert_eq!(mock.log(), ["connect"]);
    }

    #[tokio::test]
    async fn both_tokens_are_checked_with_slack() {
        let me = json!({ "ok": true, "user_id": ME, "bot_id": "B0TESTBOT" });
        let good = secrets("xoxb-fake", "xapp-fake");
        let (mock, slack) = serve(opened(), me.clone(), Vec::new()).await;
        let url = slack.api.url;
        let identity = TEST_API.scope(url.clone(), validate(&good)).await;
        assert_eq!(identity.as_deref(), Ok(ME));
        let calls: Vec<_> = mock
            .calls()
            .into_iter()
            .map(|(name, auth, _)| (name, auth))
            .collect();
        assert_eq!(
            calls,
            [
                ("auth.test".to_owned(), "Bearer xoxb-fake".to_owned()),
                (
                    "apps.connections.open".to_owned(),
                    "Bearer xapp-fake".to_owned()
                ),
            ]
        );
        // Checking the app-level token opens no session.
        assert!(mock.log().is_empty());

        for bad in [
            secrets("xapp-fake", "xoxb-fake"),
            secrets("xoxp-fake", "xapp-fake"),
            secrets("xoxb-", "xapp-fake"),
            secrets("xoxb-fake", ""),
            secrets("xoxb-fake\n", "xapp-fake"),
        ] {
            let result = TEST_API.scope(url.clone(), validate(&bad)).await;
            assert_eq!(result, Err(Fault::Invalid));
        }
        assert_eq!(mock.calls().len(), 2);

        let error = |error: &str| json!({ "ok": false, "error": error });
        for (open, reply, expected) in [
            (opened(), error("invalid_auth"), Fault::Invalid),
            (error("invalid_auth"), me.clone(), Fault::Invalid),
            (error("missing_scope"), me, Fault::Forbidden),
            (
                opened(),
                json!({ "ok": true, "user_id": USER }),
                Fault::Invalid,
            ),
            (
                opened(),
                json!({ "ok": true, "user_id": "?", "bot_id": "B0TESTBOT" }),
                Fault::Unavailable,
            ),
        ] {
            let (_mock, slack) = serve(open, reply.clone(), Vec::new()).await;
            let result = TEST_API.scope(slack.api.url, validate(&good)).await;
            assert_eq!(result, Err(expected), "{reply}");
        }
    }

    #[tokio::test]
    async fn messages_post_literally_where_asked() {
        let posted = json!({ "ok": true, "channel": ROOM, "ts": "1700000001.000100" });
        let (mock, slack) = serve(opened(), posted, Vec::new()).await;
        let mut c = connection();
        c.config.rules.broadcast = true;
        let threaded = |op| Operation {
            thread: Some(PARENT.into()),
            ..operation(op, ROOM)
        };
        for op in [
            operation("send", ROOM),
            operation("reply", ROOM),
            threaded("send"),
            threaded("reply"),
        ] {
            assert_eq!(
                run(&slack, &op, &c).await.as_deref(),
                Ok("1700000001.000100")
            );
        }
        c.config.rules.broadcast = false;
        run(&slack, &threaded("reply"), &c).await.expect("reply");

        let calls = mock.calls();
        assert!(calls.iter().all(|(name, auth, body)| {
            name == "chat.postMessage"
                && auth == "Bearer xoxb-fake"
                && body["channel"] == ROOM
                && body["text"] == "&lt;!channel&gt; hi"
        }));
        let places: Vec<_> = calls
            .iter()
            .map(|(_, _, body)| {
                (
                    body["thread_ts"].as_str(),
                    body["reply_broadcast"].as_bool(),
                )
            })
            .collect();
        assert_eq!(
            places,
            [
                (None, None),
                (None, None),
                (Some(PARENT), None),
                (Some(PARENT), Some(true)),
                (Some(PARENT), None),
            ]
        );
    }

    #[tokio::test]
    async fn reactions_settle_and_failures_keep_their_category() {
        for (op, reply, method, expected) in [
            (
                "react",
                json!({ "ok": true }),
                "reactions.add",
                Ok("reacted"),
            ),
            (
                "react",
                json!({ "ok": false, "error": "already_reacted" }),
                "reactions.add",
                Ok("reacted"),
            ),
            (
                "unreact",
                json!({ "ok": false, "error": "no_reaction" }),
                "reactions.remove",
                Ok("unreacted"),
            ),
            (
                "unreact",
                json!({ "ok": false, "error": "message_not_found" }),
                "reactions.remove",
                Err(Fault::Invalid),
            ),
            (
                "reply",
                json!({ "ok": false, "error": "not_in_channel" }),
                "chat.postMessage",
                Err(Fault::Forbidden),
            ),
            // Posted, but nothing can refer to it.
            (
                "send",
                json!({ "ok": true }),
                "chat.postMessage",
                Err(Fault::Unavailable),
            ),
        ] {
            let (mock, slack) = serve(opened(), reply.clone(), Vec::new()).await;
            let result = run(&slack, &operation(op, ROOM), &connection()).await;
            assert_eq!(
                result.as_deref().map_err(|fault| *fault),
                expected,
                "{op} {reply}"
            );
            let calls = mock.calls();
            assert_eq!(calls.len(), 1, "{op}");
            assert_eq!(calls[0].0, method);
            if op.ends_with("react") {
                assert_eq!(
                    calls[0].2,
                    json!({ "channel": ROOM, "timestamp": TS, "name": "eyes" })
                );
            }
        }
    }

    #[tokio::test]
    async fn a_status_shows_and_clears_in_its_thread() {
        let (mock, slack) = serve(opened(), json!({ "ok": true }), Vec::new()).await;
        for (op, status, done) in [("typing", TYPING, "typing"), ("stop_typing", "", "stopped")] {
            let op = Operation {
                op: op.into(),
                channel: ROOM.into(),
                thread: Some(PARENT.into()),
                ..Default::default()
            };
            assert_eq!(run(&slack, &op, &connection()).await.as_deref(), Ok(done));
            let (method, auth, body) = mock.calls().pop().expect("a call");
            assert_eq!(method, "assistant.threads.setStatus");
            assert_eq!(auth, "Bearer xoxb-fake");
            assert_eq!(
                body,
                json!({ "channel_id": ROOM, "thread_ts": PARENT, "status": status })
            );
        }
        assert_eq!(mock.calls().len(), 2);
    }

    #[tokio::test]
    async fn a_draft_becomes_the_answer_or_goes() {
        let posted = json!({ "ok": true, "channel": ROOM, "ts": TS });
        let (mock, slack) = serve(opened(), posted, Vec::new()).await;
        let mut c = connection();
        // A draft is never shown outside its thread.
        c.config.rules.broadcast = true;
        let draft = |thread: Option<&str>| Operation {
            op: "draft".into(),
            channel: ROOM.into(),
            thread: thread.map(str::to_owned),
            ..Default::default()
        };
        for thread in [None, Some(PARENT)] {
            assert_eq!(run(&slack, &draft(thread), &c).await.as_deref(), Ok(TS));
            let (method, _, body) = mock.calls().pop().expect("a call");
            assert_eq!(method, "chat.postMessage");
            assert_eq!(body["text"], TYPING);
            assert_eq!(body["thread_ts"].as_str(), thread);
            assert!(body["reply_broadcast"].is_null());
        }

        let mut finish = operation("finish_draft", ROOM);
        finish.text = "<!channel> *hi* & bye".into();
        assert_eq!(run(&slack, &finish, &c).await.as_deref(), Ok(TS));
        let (method, _, body) = mock.calls().pop().expect("a call");
        assert_eq!(method, "chat.update");
        assert_eq!(
            body,
            json!({
                "channel": ROOM,
                "ts": TS,
                "text": "&lt;!channel&gt; *hi* &amp; bye",
                "parse": "none",
                "blocks": [{
                    "type": "rich_text",
                    "elements": [{
                        "type": "rich_text_section",
                        "elements": [{ "type": "text", "text": "<!channel> *hi* & bye" }],
                    }],
                }],
            })
        );

        let discard = operation("discard_draft", ROOM);
        assert_eq!(run(&slack, &discard, &c).await.as_deref(), Ok("discarded"));
        let (method, _, body) = mock.calls().pop().expect("a call");
        assert_eq!(method, "chat.delete");
        assert_eq!(body, json!({ "channel": ROOM, "ts": TS }));
        assert_eq!(mock.calls().len(), 4);
    }

    #[tokio::test]
    async fn an_answer_an_update_cannot_show_leaves_the_draft() {
        let (mock, slack) = serve(opened(), json!({ "ok": true }), Vec::new()).await;
        let mut c = connection();
        c.config.rules.broadcast = true;
        let finish = |text: String, thread: Option<&str>| Operation {
            text,
            thread: thread.map(str::to_owned),
            ..operation("finish_draft", ROOM)
        };
        for op in [
            finish("hi".into(), Some(PARENT)),
            finish("see https://example.com".into(), None),
            // Within the limit only until it is escaped.
            finish("&".repeat(MAX_SAY_CHARS), None),
        ] {
            assert_eq!(run(&slack, &op, &c).await, Err(Fault::Invalid));
        }
        assert!(mock.calls().is_empty());
        let full = finish("\u{ac00}".repeat(MAX_SAY_CHARS), None);
        assert_eq!(run(&slack, &full, &c).await.as_deref(), Ok(TS));
    }

    #[tokio::test]
    async fn status_and_draft_refusals_differ_from_outages() {
        for (op, error, expected) in [
            ("typing", "missing_scope", Err(Fault::Forbidden)),
            (
                "typing",
                "method_not_supported_for_channel_type",
                Err(Fault::Forbidden),
            ),
            ("typing", "invalid_thread_ts", Err(Fault::Invalid)),
            ("typing", "internal_error", Err(Fault::Unavailable)),
            ("finish_draft", "message_not_found", Err(Fault::Invalid)),
            ("finish_draft", "cant_update_message", Err(Fault::Forbidden)),
            ("finish_draft", "update_failed", Err(Fault::Unavailable)),
            ("discard_draft", "message_not_found", Ok("discarded")),
            (
                "discard_draft",
                "cant_delete_message",
                Err(Fault::Forbidden),
            ),
            ("discard_draft", "fatal_error", Err(Fault::Unavailable)),
            // Neither says that the message is gone.
            ("discard_draft", "invalid_arguments", Err(Fault::Invalid)),
            (
                "discard_draft",
                "message_not_in_streaming_state",
                Err(Fault::Conflict),
            ),
        ] {
            let reply = json!({ "ok": false, "error": error });
            let (mock, slack) = serve(opened(), reply, Vec::new()).await;
            let op = Operation {
                thread: Some(PARENT.into()),
                ..operation(op, ROOM)
            };
            let result = run(&slack, &op, &connection()).await;
            assert_eq!(
                result.as_deref().map_err(|fault| *fault),
                expected,
                "{} {error}",
                op.op
            );
            assert_eq!(mock.calls().len(), 1, "{} {error}", op.op);
        }
    }

    #[tokio::test]
    async fn refused_operations_send_nothing() {
        let (mock, slack) = serve(opened(), json!({ "ok": true, "ts": TS }), Vec::new()).await;
        let mut c = connection();
        for room in ["C0OTHERROOM", DM, USER, "#general", ""] {
            for op in [
                "send",
                "reply",
                "react",
                "unreact",
                "typing",
                "stop_typing",
                "draft",
                "finish_draft",
                "discard_draft",
            ] {
                let result = run(&slack, &operation(op, room), &c).await;
                assert_eq!(result, Err(Fault::Forbidden), "{op} {room}");
            }
        }
        // Direct messages open no other channel, and only an answer goes to
        // one, also with every channel open.
        c.config.rules.dm = true;
        let posing = |op: &str, channel: &str| Operation {
            dm: !channel.starts_with('D'),
            ..operation(op, channel)
        };
        let other = run(&slack, &operation("reply", "C0OTHERROOM"), &c).await;
        assert_eq!(other, Err(Fault::Forbidden));
        for all_rooms in [false, true] {
            c.config.all_rooms = all_rooms;
            for op in [
                operation("send", DM),
                posing("send", DM),
                posing("reply", DM),
                posing("reply", "C0OTHERROOM"),
                operation("send", USER),
            ] {
                let result = run(&slack, &op, &c).await;
                assert_eq!(result, Err(Fault::Forbidden), "{} {}", op.op, op.channel);
            }
        }
        c.config.blocked_rooms = vec!["C0OTHERROOM".into()];
        let blocked = run(&slack, &operation("send", "C0OTHERROOM"), &c).await;
        assert_eq!(blocked, Err(Fault::Forbidden));
        assert!(mock.calls().is_empty());
        let open = run(&slack, &operation("send", "C0THIRDROOM"), &c).await;
        assert_eq!(open.as_deref(), Ok(TS));
        c.config.all_rooms = false;
        let sent = mock.calls().len();

        let invalid = |op: &str, change: fn(&mut Operation)| {
            let mut operation = operation(op, ROOM);
            change(&mut operation);
            operation
        };
        for op in [
            invalid("send", |op| op.text = "  ".into()),
            invalid("send", |op| op.text = "a".repeat(MAX_SAY_CHARS + 1)),
            invalid("send", |op| op.thread = Some("C0OTHERROOM".into())),
            invalid("reply", |op| op.message = String::new()),
            invalid("react", |op| op.emoji = "\u{1f440}".into()),
            invalid("unreact", |op| op.message = "../x".into()),
            operation("typing", ROOM),
            operation("stop_typing", ROOM),
            invalid("draft", |op| op.thread = Some("then".into())),
            invalid("finish_draft", |op| op.message = "../x".into()),
            invalid("discard_draft", |op| op.message = String::new()),
            operation("delete", ROOM),
        ] {
            assert_eq!(run(&slack, &op, &c).await, Err(Fault::Invalid), "{}", op.op);
        }
        assert_eq!(mock.calls().len(), sent);

        assert_eq!(
            run(&slack, &operation("reply", DM), &c).await.as_deref(),
            Ok(TS)
        );
    }
}
