//! Slack side of a managed connection ([`Connection`]): identifies the bot,
//! runs one Socket Mode session, and performs one Web API operation.
//!
//! Only messages people wrote reach the runtime, and only from events Slack
//! authorized for this very bot: an app-level token of another app, or
//! events subscribed for a user, deliver nothing. The app needs the bot
//! events `message.channels`, `message.groups`, and `message.im` as far as
//! it should read them; `app_mention` alone delivers mentions only.

use serde_json::{Value, json};

use super::{Api, Link, channel, object, plain, reaction, say, timestamp, token, update};
use crate::Fault;
use crate::channels::commands::Operation;
use crate::channels::policy::Incoming;
use crate::channels::registry::{Connection, Secrets};
use crate::channels::runtime;
use crate::http::AppState;

/// The built-in Slackbot; its messages carry no `bot_id`.
const SLACKBOT: &str = "USLACKBOT";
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
            .map_err(|_| Fault::Unavailable)?,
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
    let me = api
        .call(&s.token, "auth.test", None)
        .await
        .map_err(rejected)?;
    let field = |name: &str| me.get(name).and_then(Value::as_str);
    if field("bot_id").is_none() {
        return Err(Fault::Invalid);
    }
    let identity = field("user_id")
        .filter(|id| object(id, b"UW"))
        .ok_or(Fault::Unavailable)?;
    api.ticket(&s.app_token).await.map_err(rejected)?;
    Ok(identity.to_owned())
}

/// Runs one Socket Mode session: `Ok` when Slack asks to reconnect.
pub(crate) async fn listen(state: &AppState, c: &Connection, s: &Secrets) -> Result<(), Fault> {
    let mut link = api()?.open(&s.app_token).await?;
    let result = session(
        &mut link,
        &c.identity,
        || runtime::connected(&c.id),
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
    identity: &str,
    connected: impl FnOnce(),
    accept: impl Fn(Incoming) -> F,
) -> Result<(), Fault> {
    link.hello().await?;
    connected();
    while let Some(envelope) = link.next().await? {
        if let Some(message) = incoming(&envelope, identity) {
            accept(message).await?;
        }
        link.ack(&envelope).await?;
    }
    Ok(())
}

/// The message a person wrote that `envelope` carries for the bot
/// `identity`, if any: never edits, joins, or anything a bot posted.
fn incoming(envelope: &Value, identity: &str) -> Option<Incoming> {
    let payload = envelope.get("payload")?;
    let authorized = |entry: &Value| {
        entry.get("is_bot") == Some(&Value::Bool(true))
            && entry.get("user_id").and_then(Value::as_str) == Some(identity)
    };
    if envelope.get("type")? != "events_api"
        || payload.get("type")? != "event_callback"
        || !payload
            .get("authorizations")?
            .as_array()?
            .iter()
            .any(authorized)
    {
        return None;
    }
    let event = payload.get("event")?;
    let field = |name: &str| event.get(name).and_then(Value::as_str);
    let set = |name: &str| event.get(name).is_some_and(|value| !value.is_null());
    // A mention arrives as both types with one `ts`; the runtime keeps one.
    if !matches!(field("type")?, "message" | "app_mention")
        || !matches!(
            field("subtype"),
            None | Some("file_share" | "thread_broadcast")
        )
        || set("bot_id")
        || set("edited")
    {
        return None;
    }
    let sender = field("user")
        .filter(|user| object(user, b"UW") && *user != identity && *user != SLACKBOT)?;
    let room = field("channel").filter(|room| object(room, b"CDG"))?;
    let id = field("ts").filter(|ts| timestamp(ts))?;
    let thread = match field("thread_ts") {
        Some(thread) if !timestamp(thread) => return None,
        thread => thread.filter(|thread| *thread != id),
    };
    let parent =
        field("parent_user_id").or_else(|| event.pointer("/root/user").and_then(Value::as_str));
    let raw = field("text")?;
    let (mentioned, other_mention) = mentions(raw, identity);
    Some(Incoming {
        id: id.to_owned(),
        room: room.to_owned(),
        thread: thread.map(str::to_owned),
        sender: sender.to_owned(),
        roles: Vec::new(),
        text: plain(raw)?,
        dm: room.starts_with('D'),
        mentioned,
        replied: thread.is_some() && parent == Some(identity),
        other_mention,
    })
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

/// Performs `op` once: the message ID for `send`, `reply`, and the draft it
/// posts or finishes, else a fixed text. A channel the connection does not
/// list, or a direct message while those are off, is `Forbidden`; a
/// malformed or unknown operation is `Invalid`. Neither sends anything.
///
/// Only `Unavailable` and `Limited` leave open whether Slack did it.
/// `finish_draft` is also `Invalid`, with the draft unchanged, for an answer
/// only a new message can show: one to broadcast from its thread, or text
/// [`update`] refuses. `discard_draft` succeeds only once the draft is gone.
pub(crate) async fn execute(c: &Connection, s: &Secrets, op: &Operation) -> Result<String, Fault> {
    let room = op.channel.as_str();
    let rules = c.config.rules_for(room);
    let allowed = if channel(room) {
        c.config.rooms.contains(&op.channel)
    } else {
        rules.dm && object(room, b"D")
    };
    if !allowed {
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
            ("chat.delete", body, "discarded")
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
        // Already there, or already gone.
        Ok(_) | Err(Fault::Conflict) => Ok(done.to_owned()),
        // The request itself is valid, so there is no such message any more.
        Err(Fault::Invalid) if op.op == "discard_draft" => Ok(done.to_owned()),
        Err(fault) => Err(fault),
    }
}

#[cfg(test)]
mod tests {
    use std::future::ready;
    use std::sync::Arc;

    use croffle_proto::MAX_CHAT_TEXT_BYTES;

    use super::super::tests::{HELLO, Mock, REFRESH, ROOM, Step, opened, serve};
    use super::super::{MAX_SAY_CHARS, TEST_API};
    use super::*;
    use crate::guard;

    const ME: &str = "U0TESTBOT";
    const USER: &str = "U0TESTUSER";
    const DM: &str = "D0TESTDM0";
    const TS: &str = "1700000000.000200";
    const PARENT: &str = "1700000000.000100";

    fn secrets(token: &str, app_token: &str) -> Secrets {
        Secrets {
            token: token.into(),
            app_token: app_token.into(),
        }
    }

    fn connection() -> Connection {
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
                "event": event,
                "authorizations": [{ "team_id": "T0TESTTEAM", "user_id": ME, "is_bot": true }],
            },
        })
    }

    fn read(changes: Value) -> Option<Incoming> {
        incoming(&envelope("e", event(changes)), ME)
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
        assert!(read(json!({ "subtype": "file_share", "files": [{}] })).is_some());
        assert!(read(json!({ "type": "app_mention" })).is_some());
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
    fn everything_but_a_persons_message_is_dropped() {
        for changes in [
            json!({ "type": "reaction_added" }),
            json!({ "subtype": "message_changed" }),
            json!({ "subtype": "channel_join" }),
            json!({ "subtype": "bot_message" }),
            json!({ "bot_id": "B0TESTBOT" }),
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
            assert!(incoming(&foreign, ME).is_none(), "{authorizations}");
        }
        let mut command = envelope("e", event(json!({})));
        command["type"] = json!("slash_commands");
        assert!(incoming(&command, ME).is_none());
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
        session(
            &mut link,
            ME,
            || mock.record("connected".into()),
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
        // Direct messages open no other channel.
        c.config.rules.dm = true;
        let other = run(&slack, &operation("reply", "C0OTHERROOM"), &c).await;
        assert_eq!(other, Err(Fault::Forbidden));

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
        assert!(mock.calls().is_empty());

        assert_eq!(
            run(&slack, &operation("reply", DM), &c).await.as_deref(),
            Ok(TS)
        );
    }
}
