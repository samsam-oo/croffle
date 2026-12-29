//! Reads earlier messages of one channel, thread, or direct message, straight
//! from Slack and without keeping any ([`crate::channels::history`]).
//!
//! `conversations.history` and `conversations.replies` list what is next to
//! the one bound they get: back from `latest`, forward from `oldest`. With
//! both, or neither, they list the newest. So every call here names the bound
//! its messages have to be next to. A page of replies also has the thread's
//! first message, whatever the bounds are and on top of the limit.
//!
//! Slack allows some apps one such call a minute and 15 messages in it, so a
//! page is a single call and never asks for more.
//!
//! The ID of a group direct message looks like a channel's. Those are nobody's
//! channel to look into, so a channel is read only once Slack told that it is
//! none, or that this app can read none ([`Reader::channel`]).

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use super::{
    Api, SLACKBOT, TYPING, api, author, channel_id, content, list, object, ok, reaches, string,
    timestamp,
};
use crate::Fault;
use crate::channels::history::{Entry, Page, Query, Target};
use crate::channels::registry::{Connection, Secrets};

const SECOND: i64 = 1_000_000;
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// A message ID as microseconds, the unit of its last digit.
type Stamp = i64;

fn stamp(ts: &str) -> Option<Stamp> {
    let (secs, micros) = ts.split_once('.').filter(|_| timestamp(ts))?;
    if micros.len() != 6 {
        return None;
    }
    secs.parse::<i64>()
        .ok()?
        .checked_mul(SECOND)?
        .checked_add(micros.parse().ok()?)
}

fn show(at: Stamp) -> String {
    format!("{}.{:06}", at / SECOND, at % SECOND)
}

/// The messages of `target` that `q` asks for, oldest first.
///
/// A page of a channel or a direct message goes on with older messages, one
/// of a thread with newer ones; `next_cursor` is the last message Slack
/// listed in that direction, also when it is not among the `messages`. Who may
/// be quoted, and what `search` looks for, is up to the caller. `partial`
/// means that something of the asked range is left out.
///
/// `Invalid` when the message asked for is not in `target` or is none that
/// people or apps wrote, or when `target` names no thread by its first
/// message. `Forbidden` for a place the connection does not allow, a group
/// direct message, and a direct message with anyone but `target.direct`.
pub(crate) async fn history(
    c: &Connection,
    s: &Secrets,
    target: Target<'_>,
    q: &Query,
) -> Result<Page, Fault> {
    if !reaches(c, target.room, target.direct.is_some()) {
        return Err(Fault::Forbidden);
    }
    if target.direct.is_some_and(|person| !object(person, b"UW")) {
        return Err(Fault::Invalid);
    }
    let id = |ts: Option<&str>| ts.map(|ts| stamp(ts).ok_or(Fault::Invalid)).transpose();
    let (thread, message) = (id(target.thread)?, id(q.message.as_deref())?);
    let cursor = id(q.cursor.as_deref())?;
    let reader = Reader {
        api: api()?,
        token: &s.token,
        identity: &c.identity,
        target,
        thread,
        show_threads: q.show_threads && thread.is_none() && target.direct.is_none(),
    };
    match (q.op.as_str(), message) {
        ("thread", None) if thread.is_none() => Err(Fault::Invalid),
        ("history" | "thread" | "search", None) => {
            reader.channel().await?;
            reader.page(cursor, q).await
        }
        ("message", Some(message)) => {
            reader.channel().await?;
            reader.message(message).await
        }
        ("around", Some(anchor)) => {
            reader.channel().await?;
            reader.around(anchor, q.limit).await
        }
        _ => Err(Fault::Invalid),
    }
}

struct Reader<'a> {
    api: Api,
    token: &'a str,
    /// The user ID of the connected bot.
    identity: &'a str,
    target: Target<'a>,
    thread: Option<Stamp>,
    show_threads: bool,
}

/// What one call listed within its bounds, oldest first. A message that is
/// not to be quoted has no entry, but still counts as listed.
struct Batch {
    found: Vec<(Stamp, Option<Entry>)>,
    /// Whether there is more in the direction of the call.
    more: bool,
    /// Whether Slack hides older messages from the workspace.
    hidden: bool,
}

impl Batch {
    fn holds(&self, at: Stamp) -> bool {
        self.found.iter().any(|(found, _)| *found == at)
    }
}

impl Reader<'_> {
    /// `Forbidden` unless the place is a direct message, which its own ID
    /// tells, or a [`shared`] channel.
    async fn channel(&self) -> Result<(), Fault> {
        if self.target.direct.is_some() {
            return Ok(());
        }
        shared(&self.api, self.token, self.target.room).await
    }

    async fn page(&self, cursor: Option<Stamp>, q: &Query) -> Result<Page, Fault> {
        let second = |at: i64| at.checked_mul(SECOND).ok_or(Fault::Invalid);
        let since = q.since.map(second).transpose()?;
        let until = q.until.map(second).transpose()?.map(|at| at - 1);
        let (from, to) = if self.thread.is_some() {
            let after = cursor.map(|at| at + 1);
            (self.thread.max(since).max(after), until)
        } else {
            let before = cursor.map(|at| at - 1);
            // Without `latest`, Slack would list what is next to `since`.
            let newest = since.map(|_| tomorrow());
            let to = [until, before].into_iter().flatten().min().or(newest);
            (since, to)
        };
        if from.zip(to).is_some_and(|(from, to)| from > to) {
            return Ok(Page::default());
        }

        let mut batch;
        let edge = if self.thread.is_some() {
            // With `latest`, Slack would list what is next to `until`.
            batch = self.fetch(from, None, q.limit).await?;
            let listed = batch.found.len();
            batch.found.retain(|(at, _)| to.is_none_or(|to| *at <= to));
            batch.more &= batch.found.len() == listed;
            // The first message comes on top of the limit.
            batch.more |= batch.found.len() > q.limit;
            batch.found.truncate(q.limit);
            batch.found.last()
        } else {
            batch = self.fetch(from, to, q.limit).await?;
            batch.found.first()
        };
        let next_cursor = edge.filter(|_| batch.more).map(|(at, _)| show(*at));
        let stuck = batch.more && next_cursor.is_none();
        let listed = batch.found.len();
        let messages: Vec<_> = batch
            .found
            .into_iter()
            .filter_map(|(_, entry)| entry)
            .collect();
        Ok(Page {
            partial: batch.hidden || stuck || messages.len() < listed,
            messages,
            next_cursor,
        })
    }

    async fn message(&self, at: Stamp) -> Result<Page, Fault> {
        let batch = self.fetch(Some(at), Some(at), 1).await?;
        let entry = batch.found.into_iter().find_map(|(_, entry)| entry);
        Ok(Page {
            messages: vec![entry.ok_or(Fault::Invalid)?],
            ..Default::default()
        })
    }

    /// The `limit` messages next to `anchor`, itself included: as many before
    /// as after it, unless one side has fewer.
    async fn around(&self, anchor: Stamp, limit: usize) -> Result<Page, Fault> {
        let first = self.thread == Some(anchor);
        let mut batch = if first {
            self.fetch(Some(anchor), None, limit).await?
        } else {
            self.fetch(None, Some(anchor), limit).await?
        };
        if !batch
            .found
            .iter()
            .any(|(at, e)| *at == anchor && e.is_some())
        {
            return Err(Fault::Invalid);
        }
        let mut partial = batch.hidden;
        if !first {
            if batch.more {
                // There are replies between the thread's first message and
                // these.
                batch.found.retain(|(at, _)| Some(*at) != self.thread);
            }
            match self.fetch(Some(anchor), None, limit).await {
                Ok(later) if later.holds(anchor) => {
                    let later = later.found.into_iter().filter(|(at, _)| *at > anchor);
                    batch.found.extend(later);
                }
                // What is before it still answers the question in part.
                Ok(_) | Err(Fault::Limited | Fault::Unavailable) => partial = true,
                Err(fault) => return Err(fault),
            }
        }

        let listed = batch.found.len();
        batch.found.retain(|(_, entry)| entry.is_some());
        partial |= batch.found.len() < listed;
        let before = batch.found.partition_point(|(at, _)| *at < anchor);
        let after = batch.found.len() - before - 1;
        let others = limit.saturating_sub(1);
        let kept = before.min((others / 2).max(others.saturating_sub(after)));
        Ok(Page {
            messages: batch
                .found
                .into_iter()
                .skip(before - kept)
                .take(limit)
                .filter_map(|(_, entry)| entry)
                .collect(),
            next_cursor: None,
            partial,
        })
    }

    /// Lists up to `limit` messages from `from` to `to`, both included, and
    /// the first message of a thread if it is within them.
    async fn fetch(
        &self,
        from: Option<Stamp>,
        to: Option<Stamp>,
        limit: usize,
    ) -> Result<Batch, Fault> {
        let limit = limit.to_string();
        let (oldest, latest) = (from.map(show), to.map(show));
        let mut form = vec![
            ("channel", self.target.room),
            ("limit", limit.as_str()),
            ("inclusive", "true"),
        ];
        form.extend(oldest.as_deref().map(|ts| ("oldest", ts)));
        form.extend(latest.as_deref().map(|ts| ("latest", ts)));
        form.extend(self.target.thread.map(|ts| ("ts", ts)));
        let method = if self.thread.is_some() {
            "conversations.replies"
        } else {
            "conversations.history"
        };
        let reply = self.api.form(self.token, method, &form).await?;
        ok(&reply)?;

        let flag = |name: &str| reply.get(name) == Some(&Value::Bool(true));
        let mut found = Vec::new();
        for message in list(&reply, "messages") {
            let at = string(message, "ts")
                .and_then(stamp)
                .ok_or(Fault::Unavailable)?;
            let parent = match string(message, "thread_ts") {
                Some(ts) => stamp(ts).ok_or(Fault::Unavailable)?,
                None => at,
            };
            // Slack answers the ID of a reply with that reply alone.
            if self.thread.is_some_and(|thread| parent != thread) {
                return Err(Fault::Invalid);
            }
            if from.is_some_and(|from| at < from) || to.is_some_and(|to| at > to) {
                continue;
            }
            // Of the replies, a channel shows only those sent to it as well.
            let shown = self.thread.is_some()
                || parent == at
                || string(message, "subtype") == Some("thread_broadcast");
            let mut entry = self.entry(message, at)?.filter(|_| shown);
            if self.show_threads
                && parent == at
                && message["reply_count"].as_u64().is_some_and(|n| n > 0)
                && let Some(root) = &mut entry
            {
                root.thread = Some(root.id.clone());
            }
            found.push((at, entry));
        }
        found.sort_by_key(|(at, _)| *at);
        found.dedup_by_key(|(at, _)| *at);
        Ok(Batch {
            found,
            more: flag("has_more"),
            hidden: flag("is_limited"),
        })
    }

    /// The message as it may be quoted, if people, apps, or the connected bot
    /// wrote it: no joins and the like, nor what Slackbot says, nor the bot's
    /// note that it is writing. One with only files has an empty text.
    fn entry(&self, message: &Value, at: Stamp) -> Result<Option<Entry>, Fault> {
        if string(message, "type") != Some("message") {
            return Ok(None);
        }
        let Some(author) = author(message).filter(|author| author.id != SLACKBOT) else {
            return Ok(None);
        };
        let own = author.id == self.identity;
        if let Some(person) = self.target.direct.filter(|_| !own) {
            if author.posted {
                return Ok(None);
            }
            if author.id != person {
                return Err(Fault::Forbidden);
            }
        }
        let text = content(message, author.posted).unwrap_or_default();
        if own && text == TYPING {
            return Ok(None);
        }
        Ok(Some(Entry {
            id: show(at),
            thread: None,
            author: author.id.to_owned(),
            text,
            at: at / SECOND,
            bot: author.posted && !author.webhook,
            webhook: author.webhook,
            // Slack has none.
            roles: Some(Vec::new()),
            bot_id: author.bot_id.map(str::to_owned),
        }))
    }
}

/// `Forbidden` unless `room` is surely no direct message, also none of a
/// group. An app without the scope to ask is fine if its scopes, which Slack
/// then lists, read channels but none of those.
pub(in crate::channels::slack) async fn shared(
    api: &Api,
    token: &str,
    room: &str,
) -> Result<(), Fault> {
    let form = [("channel", room)];
    let reply = api.form(token, "conversations.info", &form).await?;
    let channel = if string(&reply, "error") == Some("missing_scope") {
        reply.get("ok") == Some(&Value::Bool(false))
            && string(&reply, "provided").is_some_and(only_channels)
    } else {
        ok(&reply)?;
        reply.get("channel").and_then(channel_id) == Some(room)
    };
    channel.then_some(()).ok_or(Fault::Forbidden)
}

/// Whether an app with the comma-separated `scopes` can read messages of
/// channels, but none of group direct messages. The old `bot` scope covers
/// both.
fn only_channels(scopes: &str) -> bool {
    let mut channels = false;
    for scope in scopes.split(',').map(str::trim) {
        let named = !scope.is_empty()
            && scope
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'.' | b'_' | b'-'));
        if !named || matches!(scope, "mpim:history" | "bot") {
            return false;
        }
        channels |= matches!(scope, "channels:history" | "groups:history");
    }
    channels
}

/// A time surely after every message, whatever the clocks say.
fn tomorrow() -> Stamp {
    (SystemTime::now() + DAY)
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|at| i64::try_from(at.as_micros()).ok())
        .unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};

    use axum::Router;
    use axum::body::Bytes;
    use axum::extract::{Path, State};
    use axum::http::{HeaderMap, StatusCode, header};
    use axum::response::Response;
    use axum::routing::post;
    use serde_json::json;
    use tokio::net::TcpListener;
    use url::{Url, form_urlencoded};

    use super::super::tests::{DM, USER, connection, secrets};
    use super::*;
    use crate::channels::slack::TEST_API;
    use crate::channels::slack::tests::ROOM;
    use crate::ingress::IngressPolicy;

    type Form = BTreeMap<String, String>;

    /// Slack with `messages`, oldest first, in the one place there is. It
    /// lists them as slack.com was seen to.
    struct Mock {
        messages: Vec<Value>,
        info: Value,
        /// The calls that list messages before Slack refuses more.
        allowed: usize,
        calls: Mutex<Vec<(String, Form)>>,
    }

    impl Mock {
        fn new(messages: Vec<Value>) -> Self {
            Self {
                messages,
                info: json!({
                    "ok": true, "channel": { "id": ROOM, "is_im": false, "is_mpim": false },
                }),
                allowed: usize::MAX,
                calls: Mutex::default(),
            }
        }

        fn list(&self, form: &Form) -> Value {
            let field = |name: &str| form.get(name).map(String::as_str);
            let thread = field("ts");
            let inclusive = field("inclusive") == Some("true");
            let (oldest, latest) = (field("oldest"), field("latest"));
            let within = |ts: &str| {
                oldest.is_none_or(|oldest| ts > oldest || inclusive && ts == oldest)
                    && latest.is_none_or(|latest| ts < latest || inclusive && ts == latest)
            };
            let first = |m: &&Value| thread.is_some() && m["ts"].as_str() == thread;
            let mut listed: Vec<_> = self
                .messages
                .iter()
                .filter(|m| match thread {
                    Some(_) => m["thread_ts"].as_str() == thread && !first(m),
                    None => {
                        m["thread_ts"].is_null()
                            || m["thread_ts"] == m["ts"]
                            || m["subtype"] == "thread_broadcast"
                    }
                })
                .filter(|m| within(m["ts"].as_str().expect("ts")))
                .collect();
            let limit: usize = field("limit").expect("limit").parse().expect("a number");
            let more = listed.len() > limit;
            if more && oldest.is_some() && latest.is_none() {
                listed.truncate(limit);
            } else if more {
                listed.drain(..listed.len() - limit);
            }
            if thread.is_none() {
                listed.reverse();
            } else if let Some(root) = self.messages.iter().find(first) {
                listed.insert(0, root);
            }
            json!({ "ok": true, "messages": listed, "has_more": more })
        }

        /// The bounds of each call that listed messages.
        fn bounds(&self) -> Vec<(Option<String>, Option<String>)> {
            let calls = self.calls.lock().expect("calls lock");
            calls
                .iter()
                .filter(|(name, _)| name != "conversations.info")
                .map(|(_, form)| (form.get("oldest").cloned(), form.get("latest").cloned()))
                .collect()
        }
    }

    async fn method(
        State(mock): State<Arc<Mock>>,
        Path(name): Path<String>,
        headers: HeaderMap,
        body: Bytes,
    ) -> Response {
        // Slack ignores a JSON body for `conversations.replies`.
        assert_eq!(
            headers[header::CONTENT_TYPE],
            "application/x-www-form-urlencoded"
        );
        assert_eq!(headers[header::AUTHORIZATION], "Bearer xoxb-fake");
        let form: Form = form_urlencoded::parse(&body).into_owned().collect();
        let mut calls = mock.calls.lock().expect("calls lock");
        calls.push((name.clone(), form.clone()));
        let listings = calls
            .iter()
            .filter(|(name, _)| name != "conversations.info")
            .count();
        let reply = match name.as_str() {
            "conversations.info" => mock.info.clone(),
            _ if listings > mock.allowed => json!({ "ok": false, "error": "ratelimited" }),
            "conversations.replies" => {
                assert!(form.contains_key("ts"));
                mock.list(&form)
            }
            "conversations.history" => mock.list(&form),
            _ => json!({ "ok": false, "error": "unknown_method" }),
        };
        crate::http::json(StatusCode::OK, reply.to_string())
    }

    async fn serve(mock: Mock) -> (Arc<Mock>, Url) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind mock");
        let addr = listener.local_addr().expect("mock address");
        let mock = Arc::new(mock);
        let app = Router::new()
            .route("/api/{method}", post(method))
            .with_state(Arc::clone(&mock));
        tokio::spawn(crate::server::serve(
            listener,
            app,
            IngressPolicy::default(),
            std::future::pending(),
        ));
        let url = Url::parse(&format!("http://{addr}/api/")).expect("mock API URL");
        (mock, url)
    }

    fn query(op: &str, limit: usize) -> Query {
        Query {
            op: op.into(),
            show_threads: true,
            message: None,
            limit,
            cursor: None,
            since: None,
            until: None,
            query: None,
            author: None,
        }
    }

    fn at(op: &str, message: &str, limit: usize) -> Query {
        Query {
            message: Some(message.into()),
            ..query(op, limit)
        }
    }

    fn channel(thread: Option<&str>) -> Target<'_> {
        Target {
            room: ROOM,
            thread,
            direct: None,
            in_thread: false,
        }
    }

    async fn read(api: &Url, c: &Connection, target: Target<'_>, q: &Query) -> Result<Page, Fault> {
        let secrets = secrets("xoxb-fake", "xapp-fake");
        TEST_API
            .scope(api.clone(), history(c, &secrets, target, q))
            .await
    }

    /// The ID of message `n`, one second after the one before.
    fn ts(n: usize) -> String {
        format!("{}.000100", 1_700_000_000 + n)
    }

    fn said(n: usize) -> Value {
        json!({ "type": "message", "user": USER, "ts": ts(n), "text": format!("m{n}") })
    }

    fn reply(n: usize, thread: usize) -> Value {
        let mut message = said(n);
        message["thread_ts"] = json!(ts(thread));
        message
    }

    fn join(n: usize) -> Value {
        let mut message = said(n);
        message["subtype"] = json!("channel_join");
        message
    }

    fn texts(page: &Page) -> Vec<&str> {
        page.messages.iter().map(|m| m.text.as_str()).collect()
    }

    #[test]
    fn message_ids_keep_every_digit() {
        for ts in ["1700000000.000100", "1.000000", "0.999999"] {
            assert_eq!(stamp(ts).map(show).as_deref(), Some(ts));
        }
        for ts in [
            "1700000000",
            "1700000000.1",
            "99999999999999999999.000000",
            "a.000100",
        ] {
            assert_eq!(stamp(ts), None, "{ts}");
        }
    }

    #[tokio::test]
    async fn a_channel_reads_back_without_gaps() {
        let mut messages: Vec<_> = (0..4).map(said).collect();
        messages[1] = reply(1, 1);
        // Neither page 2, all joins, nor the thread loses or repeats any.
        messages.extend([reply(4, 1), join(5), join(6), join(7)]);
        let mut broadcast = reply(8, 1);
        broadcast["subtype"] = json!("thread_broadcast");
        messages.extend([broadcast, said(9), said(10)]);
        let (_mock, api) = serve(Mock::new(messages)).await;

        let mut q = query("history", 3);
        let mut pages = Vec::new();
        loop {
            let page = read(&api, &connection(), channel(None), &q)
                .await
                .expect("page");
            pages.push((texts(&page).join(" "), page.partial));
            q.cursor = page.next_cursor;
            if q.cursor.is_none() {
                break;
            }
        }
        let expected = [
            ("m8 m9 m10", false),
            ("", true),
            ("m1 m2 m3", false),
            ("m0", false),
        ];
        assert_eq!(
            pages,
            expected.map(|(text, partial)| (text.to_owned(), partial))
        );
    }

    #[tokio::test]
    async fn only_thread_roots_with_replies_offer_a_thread_to_read() {
        let mut root = reply(1, 1);
        root["reply_count"] = json!(2);
        let mut broadcast = reply(3, 1);
        broadcast["subtype"] = json!("thread_broadcast");
        let mut empty = reply(4, 4);
        empty["reply_count"] = json!(0);
        let messages = vec![said(0), root, reply(2, 1), broadcast, empty];
        let (_mock, api) = serve(Mock::new(messages)).await;
        let c = connection();
        let mut q = query("history", 5);
        let page = read(&api, &c, channel(None), &q).await.expect("history");
        let threads: Vec<_> = page.messages.iter().map(|m| m.thread.as_deref()).collect();
        let root = ts(1);
        assert_eq!(threads, [None, Some(root.as_str()), None, None]);
        let thread = channel(page.messages[1].thread.as_deref());
        let page = read(&api, &c, thread, &query("thread", 5))
            .await
            .expect("thread");
        assert_eq!(texts(&page), ["m1", "m2", "m3"]);

        q.show_threads = false;
        let page = read(&api, &c, channel(None), &q).await.expect("history");
        assert!(page.messages.iter().all(|m| m.thread.is_none()));
    }

    #[tokio::test]
    async fn times_bound_a_page_but_do_not_turn_it() {
        let mut messages: Vec<_> = (0..10).map(said).collect();
        messages.extend((10..20).map(|n| reply(n, 0)));
        messages[0] = reply(0, 0);
        let (_mock, api) = serve(Mock::new(messages)).await;
        let c = connection();
        let root = ts(0);
        let second = |n: i64| Some(1_700_000_000 + n);

        // Always the newest since then, not those right after it.
        let since = Query {
            since: second(3),
            ..query("history", 3)
        };
        let page = read(&api, &c, channel(None), &since).await.expect("page");
        assert_eq!(texts(&page), ["m7", "m8", "m9"]);
        assert_eq!(page.next_cursor, Some(ts(7)));
        let rest = Query {
            cursor: Some(ts(5)),
            ..since
        };
        let page = read(&api, &c, channel(None), &rest).await.expect("page");
        assert_eq!(
            (texts(&page), page.next_cursor.is_none()),
            (vec!["m3", "m4"], true)
        );

        // A thread starts at its earliest, and ends before `until`.
        let until = Query {
            since: second(11),
            until: second(14),
            ..query("thread", 2)
        };
        let page = read(&api, &c, channel(Some(&root)), &until)
            .await
            .expect("page");
        assert_eq!(texts(&page), ["m11", "m12"]);
        let rest = Query {
            cursor: page.next_cursor,
            ..until
        };
        let page = read(&api, &c, channel(Some(&root)), &rest)
            .await
            .expect("page");
        assert_eq!(
            (texts(&page), page.next_cursor.is_none()),
            (vec!["m13"], true)
        );
    }

    #[tokio::test]
    async fn a_thread_reads_forward_and_starts_once() {
        let messages = [0, 1, 2, 3, 4].map(|n| reply(n, 0));
        let (_mock, api) = serve(Mock::new(messages.to_vec())).await;
        let root = ts(0);
        for (limit, expected) in [
            (1, vec!["m0", "m1", "m2", "m3", "m4"]),
            (2, vec!["m0 m1", "m2 m3", "m4"]),
            (5, vec!["m0 m1 m2 m3 m4"]),
        ] {
            let mut q = query("thread", limit);
            let mut pages = Vec::new();
            loop {
                let page = read(&api, &connection(), channel(Some(&root)), &q)
                    .await
                    .expect("page");
                pages.push(texts(&page).join(" "));
                q.cursor = page.next_cursor;
                if q.cursor.is_none() {
                    break;
                }
            }
            assert_eq!(pages, expected, "{limit}");
        }
    }

    #[tokio::test]
    async fn the_messages_around_one_are_those_next_to_it() {
        let messages: Vec<_> = (0..30).map(said).collect();
        let (mock, api) = serve(Mock::new(messages)).await;
        let c = connection();
        for (anchor, expected) in [
            (15, ["m13", "m14", "m15", "m16", "m17"]),
            (1, ["m0", "m1", "m2", "m3", "m4"]),
            (29, ["m25", "m26", "m27", "m28", "m29"]),
        ] {
            let page = read(&api, &c, channel(None), &at("around", &ts(anchor), 5))
                .await
                .expect("page");
            assert_eq!(texts(&page), expected);
            assert!(!page.partial && page.next_cursor.is_none());
        }
        assert_eq!(
            mock.bounds()[..2],
            [(None, Some(ts(15))), (Some(ts(15)), None)]
        );

        let thread: Vec<_> = (0..30).map(|n| reply(n, 0)).collect();
        let (mock, api) = serve(Mock::new(thread)).await;
        let root = ts(0);
        // The first message is not next to these.
        let page = read(&api, &c, channel(Some(&root)), &at("around", &ts(15), 5))
            .await
            .expect("page");
        assert_eq!(texts(&page), ["m13", "m14", "m15", "m16", "m17"]);
        let page = read(&api, &c, channel(Some(&root)), &at("around", &root, 3))
            .await
            .expect("page");
        assert_eq!(texts(&page), ["m0", "m1", "m2"]);
        assert_eq!(mock.bounds().len(), 3);
    }

    #[tokio::test]
    async fn a_rate_limit_is_told_and_leaves_what_was_read() {
        let limited = |allowed| Mock {
            allowed,
            ..Mock::new((0..9).map(said).collect())
        };
        let c = connection();
        let (_mock, api) = serve(limited(1)).await;
        let page = read(&api, &c, channel(None), &at("around", &ts(4), 3))
            .await
            .expect("page");
        assert_eq!((texts(&page), page.partial), (vec!["m2", "m3", "m4"], true));

        let (mock, api) = serve(limited(0)).await;
        for q in [query("history", 3), at("around", &ts(4), 3)] {
            let page = read(&api, &c, channel(None), &q).await;
            assert_eq!(page.err(), Some(Fault::Limited));
        }
        assert_eq!(mock.bounds().len(), 2);
    }

    #[tokio::test]
    async fn one_message_is_found_only_where_it_was_asked_for() {
        let messages = vec![reply(0, 0), reply(1, 0), said(2), join(3), said(4)];
        let (_mock, api) = serve(Mock::new(messages)).await;
        let c = connection();
        let (root, inner, other) = (ts(0), ts(1), ts(2));
        for (thread, n, expected) in [
            (None, 2, Some("m2")),
            (None, 0, Some("m0")),
            (Some(&root), 0, Some("m0")),
            (Some(&root), 1, Some("m1")),
            // Of a thread, of the channel, of nobody, and none at all.
            (None, 1, None),
            (Some(&root), 2, None),
            (None, 3, None),
            (None, 5, None),
            // Not the first message of its thread, or a thread of its own.
            (Some(&inner), 1, None),
            (Some(&other), 1, None),
        ] {
            let target = channel(thread.map(String::as_str));
            for op in ["message", "around"] {
                let page = read(&api, &c, target, &at(op, &ts(n), 3)).await;
                match expected {
                    Some(text) => assert!(texts(&page.expect("page")).contains(&text), "{op} {n}"),
                    None => assert_eq!(page.err(), Some(Fault::Invalid), "{op} {thread:?} {n}"),
                }
            }
        }
    }

    #[tokio::test]
    async fn authors_and_alerts_are_told_as_in_live_messages() {
        let c = connection();
        let post = |n: usize, changes: Value| {
            let mut message = said(n);
            for (key, value) in changes.as_object().expect("changes") {
                message[key] = value.clone();
            }
            message
        };
        let card = json!([{ "blocks": [
            { "type": "section", "text": { "type": "mrkdwn", "text": "TypeError &amp; more" } },
        ] }]);
        let sentry = json!({
            "user": "U0SENTRY0", "bot_id": "B0SENTRY0", "text": "", "attachments": card,
        });
        let webhook = json!({
            "user": null, "bot_id": "B0HOOK000", "subtype": "bot_message", "text": "down",
        });
        let own = |text: &str| json!({ "user": c.identity, "bot_id": "B0TESTBOT", "text": text });
        let (_mock, api) = serve(Mock::new(vec![
            // What a person's message previews is not theirs.
            post(0, json!({ "attachments": card })),
            post(1, sentry),
            post(2, webhook),
            post(3, own("an answer")),
        ]))
        .await;
        let page = read(&api, &c, channel(None), &query("history", 9))
            .await
            .expect("page");
        let entries: Vec<_> = page
            .messages
            .iter()
            .map(|m| (m.author.as_str(), m.text.as_str(), m.bot, m.webhook))
            .collect();
        assert_eq!(
            entries,
            [
                (USER, "m0", false, false),
                ("U0SENTRY0", "TypeError & more", true, false),
                ("B0HOOK000", "down", false, true),
                (c.identity.as_str(), "an answer", true, false),
            ]
        );
        assert_eq!(page.messages[1].bot_id.as_deref(), Some("B0SENTRY0"));
        assert_eq!(
            (&page.messages[0].id, page.messages[0].at),
            (&ts(0), 1_700_000_000)
        );
        assert!(!page.partial);

        let (_mock, api) = serve(Mock::new(vec![
            post(0, own(TYPING)),
            post(1, json!({ "user": SLACKBOT })),
            post(2, json!({ "user": null })),
            post(
                3,
                json!({ "text": "", "files": [{}], "subtype": "file_share" }),
            ),
        ]))
        .await;
        let page = read(&api, &c, channel(None), &query("history", 9))
            .await
            .expect("page");
        assert_eq!((texts(&page), page.partial), (vec![""], true));
    }

    #[tokio::test]
    async fn a_group_direct_message_is_no_channel() {
        let kind = |im: Value, mpim: Value| {
            let channel = json!({ "id": ROOM, "is_im": im, "is_mpim": mpim });
            json!({ "ok": true, "channel": channel })
        };
        let unscoped = |provided: Value| {
            let error = "missing_scope";
            json!({ "ok": false, "error": error, "provided": provided })
        };
        for (info, expected) in [
            (kind(json!(false), json!(false)), None),
            (kind(json!(false), json!(true)), Some(Fault::Forbidden)),
            (kind(json!(true), json!(false)), Some(Fault::Forbidden)),
            (kind(json!(false), json!(null)), Some(Fault::Forbidden)),
            (
                json!({ "ok": true, "channel": {
                    "id": "C0OTHERROOM", "is_im": false, "is_mpim": false,
                }}),
                Some(Fault::Forbidden),
            ),
            (json!({ "ok": true }), Some(Fault::Forbidden)),
            (
                unscoped(json!("chat:write,channels:history,groups:history")),
                None,
            ),
            (unscoped(json!("groups:history")), None),
            (
                unscoped(json!("channels:history, mpim:history")),
                Some(Fault::Forbidden),
            ),
            (
                unscoped(json!("channels:history,bot")),
                Some(Fault::Forbidden),
            ),
            // Slack listed none that reads a channel, or no list at all.
            (
                unscoped(json!("chat:write,im:history")),
                Some(Fault::Forbidden),
            ),
            (
                unscoped(json!("channels:history,,chat:write")),
                Some(Fault::Forbidden),
            ),
            (
                unscoped(json!("channels:history mpim:history")),
                Some(Fault::Forbidden),
            ),
            (
                unscoped(json!(["channels:history"])),
                Some(Fault::Forbidden),
            ),
            (unscoped(json!("")), Some(Fault::Forbidden)),
            (unscoped(json!(null)), Some(Fault::Forbidden)),
            (
                json!({ "ok": false, "error": "channel_not_found" }),
                Some(Fault::Forbidden),
            ),
            (
                json!({ "ok": false, "error": "ratelimited" }),
                Some(Fault::Limited),
            ),
        ] {
            let (mock, api) = serve(Mock {
                info: info.clone(),
                ..Mock::new(vec![said(0)])
            })
            .await;
            for q in [
                query("history", 3),
                at("message", &ts(0), 1),
                at("around", &ts(0), 3),
            ] {
                let page = read(&api, &connection(), channel(None), &q).await;
                assert_eq!(page.err(), expected, "{} {info}", q.op);
            }
            assert_eq!(mock.bounds().is_empty(), expected.is_some(), "{info}");
        }
    }

    #[tokio::test]
    async fn a_direct_message_is_read_for_its_own_person_only() {
        let mut c = connection();
        c.config.rules.dm = true;
        let mut answer = said(1);
        answer["user"] = json!(c.identity);
        answer["bot_id"] = json!("B0TESTBOT");
        let mut app = said(2);
        app["bot_id"] = json!("B0SENTRY0");
        let (mock, api) = serve(Mock::new(vec![said(0), answer, app])).await;
        let direct = |person| Target {
            room: DM,
            thread: None,
            direct: Some(person),
            in_thread: false,
        };
        let q = query("history", 3);
        let page = read(&api, &c, direct(USER), &q).await.expect("page");
        assert_eq!(texts(&page), ["m0", "m1"]);
        let page = read(&api, &c, direct("U0OTHER00"), &q).await;
        assert_eq!(page.err(), Some(Fault::Forbidden));
        let calls = mock.calls.lock().expect("calls lock").len();
        assert_eq!((calls, mock.bounds().len()), (2, 2));
    }

    #[tokio::test]
    async fn places_and_questions_out_of_bounds_reach_no_slack() {
        let (mock, api) = serve(Mock::new(vec![said(0)])).await;
        let mut c = connection();
        c.config.all_rooms = true;
        c.config.blocked_rooms = vec!["C0OTHERROOM".into()];
        let q = query("history", 3);
        for (room, direct) in [
            ("C0OTHERROOM", None),
            (DM, None),
            (DM, Some(USER)),
            (ROOM, Some(USER)),
            ("#general", None),
        ] {
            let target = Target {
                room,
                direct,
                ..channel(None)
            };
            let page = read(&api, &c, target, &q).await;
            assert_eq!(page.err(), Some(Fault::Forbidden), "{room} {direct:?}");
        }
        for (thread, q) in [
            (Some("then"), query("thread", 3)),
            (None, query("thread", 3)),
            (None, query("message", 3)),
            (None, at("around", "now", 3)),
            (None, query("delete", 3)),
            (
                None,
                Query {
                    cursor: Some("bmV4dF90czox".into()),
                    ..query("history", 3)
                },
            ),
        ] {
            let page = read(&api, &c, channel(thread), &q).await;
            assert_eq!(page.err(), Some(Fault::Invalid), "{thread:?} {}", q.op);
        }
        assert!(mock.calls.lock().expect("calls lock").is_empty());
    }
}
