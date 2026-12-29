//! Reads one page of older messages of a room, a thread, or a direct message
//! from Discord's REST API.
//!
//! What is read is looked up first, whatever the configuration lists, since
//! IDs of channels, threads, and direct messages look alike. People who see
//! a room need not see its private threads, so one is read only for a message
//! written in it ([`Target::in_thread`]).
//!
//! Without the permission to read the history Discord answers with no
//! messages at all, so an empty page is `partial`.
//!
//! The rules and the people allowed are applied by [`crate::channels::history`].

use std::collections::HashMap;

use reqwest::Method;
use serde_json::Value;
use tokio::time::{Instant, timeout, timeout_at};

use super::{
    DIRECT, LOOKUP, Link, Post, forum, id, link, parent, regular, roles_decide, snowflake,
};
use crate::channels::history::{Entry, Page, Query, Target, at};
use crate::channels::registry::{Connection, Secrets};
use crate::{Fault, outbound};

/// The first moment a Discord ID can name, in Unix milliseconds.
const EPOCH: i64 = 1_420_070_400_000;
/// The bits of an ID below its milliseconds.
const TIME_SHIFT: u32 = 22;
/// The type of the first message of a thread started from a message, which
/// it only refers to.
const STARTER: u64 = 21;
/// The type of a private thread.
pub(super) const PRIVATE: u64 = 12;
/// Discord can report the thread without embedding its channel object.
const HAS_THREAD: u64 = 1 << 5;

/// The page of `target` that `q` asks for, oldest message first.
///
/// `Forbidden` unless `target` is a server channel `c` allows, a thread of
/// one, or the direct messages of the one allowed user it names. `Invalid`
/// for a message that is not there or that nobody wrote.
pub(crate) async fn history(
    c: &Connection,
    s: &Secrets,
    target: Target<'_>,
    q: &Query,
) -> Result<Page, Fault> {
    let link = link(s)?;
    let channel = locate(&link, c, target).await?;
    let place = Place {
        link: &link,
        me: &c.identity,
        target,
    };
    let mut page = match q.op.as_str() {
        "thread" if target.thread.is_none() => return Err(Fault::Invalid),
        "history" | "search" | "thread" => place.older(q).await?,
        "message" => place.message(anchor(q)?).await?,
        "around" => place.around(anchor(q)?, q.limit).await?,
        _ => return Err(Fault::Invalid),
    };
    if let Some(guild) = id(&channel["guild_id"]) {
        identify(&link, c, target.room, guild, &mut page.messages).await;
    }
    Ok(page)
}

/// The channel, thread, or direct message `target` names, if `c` may read it.
async fn locate(link: &Link, c: &Connection, target: Target<'_>) -> Result<Value, Fault> {
    let Target {
        room,
        thread,
        direct,
        in_thread,
    } = target;
    if !snowflake(room) || thread.is_some_and(|id| !snowflake(id)) {
        return Err(Fault::Invalid);
    }
    let config = &c.config;
    let allowed = match direct {
        Some(user) => thread.is_none() && config.rules.dm && config.allows_user(user, &[], true),
        None => {
            config.allows_room(room)
                && thread.is_none_or(|id| !config.all_rooms || config.allows_room(id))
        }
    };
    if !allowed {
        return Err(Fault::Forbidden);
    }
    let channel = timeout(LOOKUP, link.channel(thread.unwrap_or(room)))
        .await
        .map_err(|_| Fault::Unavailable)??;
    let found = match (direct, thread) {
        (Some(user), _) => {
            channel["type"] == DIRECT
                && channel["recipients"]
                    .as_array()
                    .is_some_and(|people| matches!(&people[..], [one] if one["id"] == user))
        }
        (None, Some(_)) => {
            (in_thread || channel["type"] != PRIVATE) && parent(&channel)? == Some(room)
        }
        (None, None) => channel["type"].as_u64().is_some_and(regular),
    };
    if !found {
        return Err(Fault::Forbidden);
    }
    // Only its posts hold messages.
    if forum(&channel) {
        return Err(Fault::Invalid);
    }
    Ok(channel)
}

/// Where messages are read; [`locate`] has checked it.
struct Place<'a> {
    link: &'a Link,
    /// The bot's own user ID.
    me: &'a str,
    target: Target<'a>,
}

impl Place<'_> {
    /// The newest messages before the cursor and `until`. Whether there are
    /// more is told by one message past the page.
    async fn older(&self, q: &Query) -> Result<Page, Fault> {
        let first = q.since.map_or(0, id_at);
        let cursor = q.cursor.as_deref().map(number).transpose()?;
        let end = q.until.map(id_at).into_iter().chain(cursor).min();
        if end.is_some_and(|end| end <= first) {
            return Ok(Page::default());
        }
        let before = end.map(|end| ("before", end));
        let mut found = self.fetch(before, q.limit + 1).await?;
        let past = found.len().saturating_sub(q.limit);
        let more = found.drain(..past).next_back();
        let mut page = self.page(&found);
        if more.is_some_and(|(id, _)| id >= first) {
            page.next_cursor = found.first().map(|(id, _)| id.to_string());
        }
        Ok(page)
    }

    /// The message `id` alone. It is asked for as the first one from its ID
    /// on, which also finds the message a thread was started from and tells
    /// one that is gone from a failure.
    async fn message(&self, id: u64) -> Result<Page, Fault> {
        let after = id.checked_sub(1).ok_or(Fault::Invalid)?;
        let found = self.fetch(Some(("after", after)), 1).await?;
        let page = self.page(&found);
        position(&page, id)?;
        Ok(page)
    }

    /// The message `id` with those nearest to it, `limit` in all.
    async fn around(&self, id: u64, limit: usize) -> Result<Page, Fault> {
        let found = self.fetch(Some(("around", id)), limit).await?;
        let mut page = self.page(&found);
        let mut at = position(&page, id)?;
        // Discord adds one to an even limit.
        while page.messages.len() > limit {
            if at > page.messages.len() / 2 {
                page.messages.remove(0);
                at -= 1;
            } else {
                page.messages.pop();
            }
        }
        Ok(page)
    }

    /// Up to `limit` messages next to an ID, or the newest ones, by ID in
    /// ascending order. Fails if one is from anywhere else.
    async fn fetch(
        &self,
        near: Option<(&str, u64)>,
        limit: usize,
    ) -> Result<Vec<(u64, Value)>, Fault> {
        let channel = self.target.thread.unwrap_or(self.target.room);
        let mut request = self
            .link
            .request(Method::GET, &["channels", channel, "messages"])?
            .query(&[("limit", limit)]);
        if let Some(near) = near {
            request = request.query(&[near]);
        }
        let found = timeout(LOOKUP, outbound::json(request))
            .await
            .map_err(|_| Fault::Unavailable)??;
        let Value::Array(found) = found else {
            return Err(Fault::Unavailable);
        };
        let mut messages = found
            .into_iter()
            .map(|message| {
                let id = id(&message["id"])
                    .filter(|_| message["channel_id"] == channel)
                    .and_then(|id| id.parse::<u64>().ok())
                    .ok_or(Fault::Unavailable)?;
                Ok((id, message))
            })
            .collect::<Result<Vec<_>, Fault>>()?;
        messages.sort_unstable_by_key(|(id, _)| *id);
        Ok(messages)
    }

    /// What was written in the messages `found`.
    fn page(&self, found: &[(u64, Value)]) -> Page {
        let messages: Vec<_> = found
            .iter()
            .filter_map(|(_, message)| self.entry(message))
            .collect();
        Page {
            partial: found.is_empty() || messages.len() < found.len(),
            messages,
            next_cursor: None,
        }
    }

    fn entry(&self, message: &Value) -> Option<Entry> {
        let message = if message["type"] == STARTER {
            let started = &message["referenced_message"];
            let root = started["id"]
                .as_str()
                .is_some_and(|id| self.target.thread == Some(id))
                && started["channel_id"] == self.target.room;
            root.then_some(started)?
        } else {
            message
        };
        // Another author with this bot's application ID is a webhook of it.
        let said = Post::written(message)
            .filter(|said| said.author == self.me || message["application_id"] != self.me)?;
        Some(Entry {
            id: said.id.to_owned(),
            thread: public_root(self.target, message, said.id).then(|| said.id.to_owned()),
            author: said.author.to_owned(),
            at: at("discord", said.id)?,
            bot: said.bot,
            webhook: said.webhook,
            text: super::with_files(said.text, &message["attachments"]).into_owned(),
            ..Entry::default()
        })
    }
}

/// Only public and announcement threads start at a parent message, sharing
/// its ID. Never let a flag override conflicting data in an embedded thread.
fn public_root(target: Target<'_>, message: &Value, root: &str) -> bool {
    if target.thread.is_some() || target.direct.is_some() {
        return false;
    }
    let thread = &message["thread"];
    if thread.is_null() {
        return message["flags"]
            .as_u64()
            .is_some_and(|flags| flags & HAS_THREAD != 0);
    }
    matches!(thread["type"].as_u64(), Some(10 | 11))
        && thread["parent_id"] == target.room
        && thread["id"] == root
}

/// Fills in the roles of the authors in server `guild`, which messages do not
/// tell, where they decide whether the author may be read. Those that cannot
/// be told in time stay `None`.
async fn identify(link: &Link, c: &Connection, room: &str, guild: &str, messages: &mut [Entry]) {
    let rules = c.config.rules_for(room);
    let deadline = Instant::now() + LOOKUP;
    let mut known: HashMap<String, Option<Vec<String>>> = HashMap::new();
    for entry in messages {
        let decide = !entry.webhook
            && entry.author != c.identity
            && (!entry.bot || rules.read_bots)
            && roles_decide(&c.config, &entry.author);
        if !decide {
            continue;
        }
        if let Some(roles) = known.get(&entry.author) {
            entry.roles.clone_from(roles);
            continue;
        }
        match timeout_at(deadline, link.member(guild, &entry.author)).await {
            Ok(Ok(roles)) => entry.roles = Some(roles),
            // This one may have left; others can still be found.
            Ok(Err(Fault::Unavailable)) => {}
            Ok(Err(_)) | Err(_) => return,
        }
        known.insert(entry.author.clone(), entry.roles.clone());
    }
}

/// The message `q` is about.
fn anchor(q: &Query) -> Result<u64, Fault> {
    number(q.message.as_deref().ok_or(Fault::Invalid)?)
}

/// Where message `id` is in `page`, `Invalid` if it is not.
fn position(page: &Page, id: u64) -> Result<usize, Fault> {
    page.messages
        .iter()
        .position(|entry| number(&entry.id) == Ok(id))
        .ok_or(Fault::Invalid)
}

fn number(id: &str) -> Result<u64, Fault> {
    if !snowflake(id) {
        return Err(Fault::Invalid);
    }
    id.parse().map_err(|_| Fault::Invalid)
}

/// The lowest ID of the Unix second `at`, which [`Query`] keeps within 32
/// bits; 0 for a time before the first ID.
fn id_at(at: i64) -> u64 {
    u64::try_from(at * 1000 - EPOCH).unwrap_or(0) << TIME_SHIFT
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use url::Url;

    use super::super::tests::{
        BOT, FORUM, Mock, ROLE, ROOM, USER, connection, mock, open, secrets,
    };
    use super::*;
    use crate::channels::discord::TEST_API;

    /// The ID of the example message in Discord's documentation, and the
    /// time in it: 2017-07-11T17:27:24.250Z.
    const EXAMPLE: u64 = 334_385_199_974_967_042;
    const EXAMPLE_AT: i64 = 1_499_794_044;

    fn query(op: &str) -> Query {
        Query {
            op: op.to_owned(),
            show_threads: true,
            message: None,
            limit: 2,
            cursor: None,
            since: None,
            until: None,
            query: None,
            author: None,
        }
    }

    fn about(op: &str, message: &str, limit: usize) -> Query {
        Query {
            message: Some(message.to_owned()),
            limit,
            ..query(op)
        }
    }

    fn room(room: &str) -> Target<'_> {
        Target {
            room,
            thread: None,
            direct: None,
            in_thread: false,
        }
    }

    fn thread<'a>(parent: &'a str, thread: &'a str) -> Target<'a> {
        Target {
            thread: Some(thread),
            ..room(parent)
        }
    }

    fn direct<'a>(channel: &'a str, user: &'a str) -> Target<'a> {
        Target {
            direct: Some(user),
            ..room(channel)
        }
    }

    async fn read(c: &Connection, api: &Url, target: Target<'_>, q: &Query) -> Result<Page, Fault> {
        TEST_API
            .scope(api.clone(), history(c, &secrets(), target, q))
            .await
    }

    /// Message `id` of `author` in `channel`, as the REST API tells it, with
    /// `extra` fields replaced.
    fn said(channel: &str, id: u64, author: &str, extra: Value) -> Value {
        let mut message = json!({
            "id": id.to_string(), "channel_id": channel, "type": 0,
            "content": format!("text {id}"), "author": {"id": author}, "embeds": [],
            "mentions": [], "mention_roles": [],
        });
        if let (Some(message), Some(extra)) = (message.as_object_mut(), extra.as_object()) {
            message.extend(extra.clone());
        }
        message
    }

    fn list(mock: &Mock, channel: &str, params: &str, messages: Value) {
        let call = format!("GET /channels/{channel}/messages?{params}");
        mock.answer(&call, 200, messages);
    }

    fn ids(page: &Page) -> Vec<&str> {
        page.messages
            .iter()
            .map(|entry| entry.id.as_str())
            .collect()
    }

    #[test]
    fn ids_and_times_agree() {
        assert!(id_at(EXAMPLE_AT) <= EXAMPLE && EXAMPLE < id_at(EXAMPLE_AT + 1));
        let second = |id: u64| at("discord", &id.to_string());
        assert_eq!(second(id_at(EXAMPLE_AT)), Some(EXAMPLE_AT));
        assert_eq!(second(id_at(EXAMPLE_AT) - 1), Some(EXAMPLE_AT - 1));
        // Before Discord, and the last time a query can name.
        assert_eq!(id_at(1), 0);
        let last = i64::from(u32::MAX);
        assert_eq!(second(id_at(last)), Some(last));
    }

    #[tokio::test]
    async fn pages_go_back_without_gaps_or_repeats() {
        let (mock, api) = mock().await;
        let c = connection();
        let text = |id| said(ROOM, id, USER, json!({}));
        let joined = said(ROOM, 204, USER, json!({"type": 7, "content": ""}));
        list(
            &mock,
            ROOM,
            "limit=3",
            json!([text(205), joined, text(203)]),
        );
        list(
            &mock,
            ROOM,
            "limit=3&before=204",
            json!([text(203), text(202)]),
        );

        let mut q = query("history");
        let page = read(&c, &api, room(ROOM), &q).await.expect("newest");
        assert_eq!(ids(&page), ["205"]);
        assert!(page.partial, "a message was left out");
        // The cursor is the oldest message seen, not the oldest one told.
        assert_eq!(page.next_cursor.as_deref(), Some("204"));

        q.cursor = page.next_cursor;
        let page = read(&c, &api, room(ROOM), &q).await.expect("older");
        assert_eq!(ids(&page), ["202", "203"]);
        assert!(!page.partial);
        assert_eq!(page.next_cursor, None);
    }

    #[tokio::test]
    async fn times_bound_the_page() {
        let (mock, api) = mock().await;
        let c = connection();
        let (first, end) = (id_at(EXAMPLE_AT), id_at(EXAMPLE_AT + 10));
        let text = |id| said(ROOM, id, USER, json!({}));
        let found = json!([text(end - 1), text(first), text(first - 1)]);
        list(&mock, ROOM, &format!("limit=3&before={end}"), found);
        let mut q = query("search");
        q.since = Some(EXAMPLE_AT);
        q.until = Some(EXAMPLE_AT + 10);
        let page = read(&c, &api, room(ROOM), &q).await.expect("page");
        assert_eq!(ids(&page), [first.to_string(), (end - 1).to_string()]);
        assert_eq!(page.messages[0].at, EXAMPLE_AT);
        assert_eq!(page.next_cursor, None, "what follows is too old");

        q.since = Some(EXAMPLE_AT - 1);
        let page = read(&c, &api, room(ROOM), &q).await.expect("page");
        assert_eq!(page.next_cursor, Some(first.to_string()));
        mock.names();

        // Nothing can be there: the end is before Discord, or the cursor
        // before the start.
        let mut early = query("history");
        early.until = Some(1);
        let mut passed = query("history");
        passed.since = Some(EXAMPLE_AT);
        passed.cursor = Some(first.to_string());
        for q in [early, passed] {
            let page = read(&c, &api, room(ROOM), &q).await.expect("empty");
            assert!(page.messages.is_empty() && page.next_cursor.is_none());
        }
        assert_eq!(mock.names(), ["GET /channels/100", "GET /channels/100"]);
    }

    #[tokio::test]
    async fn only_the_verified_place_is_read() {
        let (mock, api) = mock().await;
        let excluded = json!({"id": "302", "type": 11, "parent_id": ROOM});
        mock.answer("GET /channels/302", 200, excluded);
        mock.answer(
            "GET /channels/503",
            200,
            json!({"id": "503", "type": 3, "recipients": [{"id": USER}, {"id": "8"}]}),
        );
        // Listed as rooms, but a direct message and a thread.
        let mut listed = connection();
        listed
            .config
            .rooms
            .extend(["500".to_owned(), "300".to_owned()]);
        let mut silent = connection();
        silent.config.rules.dm = false;
        let named = connection();
        let open = open();
        for (c, target, fault) in [
            (&named, room("101"), Fault::Forbidden),
            (&named, room("500"), Fault::Forbidden),
            (&listed, room("500"), Fault::Forbidden),
            (&listed, room("300"), Fault::Forbidden),
            (&open, room("101"), Fault::Forbidden),
            (&open, room("300"), Fault::Forbidden),
            (&open, room("500"), Fault::Forbidden),
            // Of another room, no thread, and excluded.
            (&named, thread(ROOM, "301"), Fault::Forbidden),
            (&named, thread(ROOM, "101"), Fault::Forbidden),
            (&named, thread("101", "301"), Fault::Forbidden),
            (&open, thread(ROOM, "302"), Fault::Forbidden),
            // Direct messages of someone else, of a stranger, of a group,
            // turned off, and a room that is none.
            (&named, direct("501", USER), Fault::Forbidden),
            (&named, direct("501", "8"), Fault::Forbidden),
            (&open, direct("500", "8"), Fault::Forbidden),
            (&named, direct("503", USER), Fault::Forbidden),
            (&silent, direct("500", USER), Fault::Forbidden),
            (&named, direct(ROOM, USER), Fault::Forbidden),
            // A forum itself has no messages.
            (&named, room(FORUM), Fault::Invalid),
            (&named, room("../100"), Fault::Invalid),
            (&named, thread(ROOM, "@me"), Fault::Invalid),
        ] {
            let refused = read(c, &api, target, &query("history")).await;
            let place = (target.room, target.thread, target.direct);
            assert_eq!(refused.err(), Some(fault), "{place:?}");
        }
        assert!(mock.names().iter().all(|call| !call.contains("messages")));
        let refused = read(&named, &api, room(ROOM), &query("thread")).await;
        assert_eq!(refused.err(), Some(Fault::Invalid), "no thread named");

        // Messages of another channel are never passed on.
        let other = said("101", 200, USER, json!({}));
        list(&mock, ROOM, "limit=3", json!([other]));
        let refused = read(&named, &api, room(ROOM), &query("history")).await;
        assert_eq!(refused.err(), Some(Fault::Unavailable));
    }

    #[tokio::test]
    async fn only_a_public_root_of_this_room_points_to_its_thread() {
        let (mock, api) = mock().await;
        let root = |id: u64, thread: Value| {
            said(
                ROOM,
                id,
                USER,
                json!({"flags": HAS_THREAD, "thread": thread}),
            )
        };
        let found = json!([
            root(205, json!({"id":"205", "type":12, "parent_id":ROOM})),
            root(204, json!({"id":"204", "type":11, "parent_id":"101"})),
            root(203, json!({"id":"999", "type":11, "parent_id":ROOM})),
            said(ROOM, 202, USER, json!({"flags": HAS_THREAD})),
            said(
                ROOM,
                201,
                USER,
                json!({"thread":{"id":"201", "type":11, "parent_id":ROOM}})
            ),
            said(ROOM, 200, USER, json!({})),
        ]);
        list(&mock, ROOM, "limit=7", found);
        let mut q = query("history");
        q.limit = 6;
        let page = read(&connection(), &api, room(ROOM), &q)
            .await
            .expect("page");
        let threads: Vec<_> = page
            .messages
            .iter()
            .filter_map(|entry| entry.thread.as_deref())
            .collect();
        assert_eq!(threads, ["201", "202"]);
    }

    #[tokio::test]
    async fn a_private_thread_is_read_only_for_a_message_in_it() {
        let (mock, api) = mock().await;
        for (id, parent) in [("303", ROOM), ("304", "101")] {
            let channel = json!({"id": id, "type": 12, "parent_id": parent});
            mock.answer(&format!("GET /channels/{id}"), 200, channel);
        }
        let c = connection();
        list(
            &mock,
            "303",
            "limit=3",
            json!([said("303", 305, USER, json!({}))]),
        );
        for op in ["history", "thread", "search"] {
            // Named by the AI of a bot, or asked about from the room.
            let named = thread(ROOM, "303");
            let refused = read(&c, &api, named, &query(op)).await;
            assert_eq!(refused.err(), Some(Fault::Forbidden), "{op}");
            assert_eq!(mock.names(), ["GET /channels/303"]);

            let inside = Target {
                in_thread: true,
                ..named
            };
            let page = read(&c, &api, inside, &query(op)).await.expect("page");
            assert_eq!(ids(&page), ["305"], "{op}");
            mock.names();
        }
        let elsewhere = Target {
            in_thread: true,
            ..thread(ROOM, "304")
        };
        let refused = read(&c, &api, elsewhere, &query("history")).await;
        assert_eq!(refused.err(), Some(Fault::Forbidden), "of another room");
    }

    #[tokio::test]
    async fn direct_messages_are_read_for_their_one_person() {
        let (mock, api) = mock().await;
        let answer = said("500", 202, BOT, json!({"author": {"id": BOT, "bot": true}}));
        let asked = said("500", 201, USER, json!({}));
        list(&mock, "500", "limit=3", json!([answer, asked]));
        let page = read(&connection(), &api, direct("500", USER), &query("history")).await;
        let page = page.expect("page");
        let told: Vec<_> = page
            .messages
            .iter()
            .map(|entry| (entry.author.as_str(), entry.bot))
            .collect();
        assert_eq!(told, [(USER, false), (BOT, true)]);
        assert_eq!(
            mock.names(),
            ["GET /channels/500", "GET /channels/500/messages?limit=3"]
        );
    }

    #[tokio::test]
    async fn a_thread_starts_with_the_message_it_is_about() {
        let (mock, api) = mock().await;
        let c = connection();
        let root = said(ROOM, 300, USER, json!({"content": "root"}));
        let starter = |message: Value| {
            let extra = json!({"type": 21, "content": "", "referenced_message": message});
            said("300", 310, USER, extra)
        };
        let reply = said("300", 311, USER, json!({}));
        list(
            &mock,
            "300",
            "limit=3",
            json!([reply, starter(root.clone())]),
        );
        let page = read(&c, &api, thread(ROOM, "300"), &query("thread")).await;
        let page = page.expect("page");
        assert_eq!(ids(&page), ["300", "311"]);
        assert_eq!(page.messages[0].text, "root");
        assert!(!page.partial);

        list(&mock, "300", "limit=1&after=299", json!([starter(root)]));
        let page = read(&c, &api, thread(ROOM, "300"), &about("message", "300", 1)).await;
        assert_eq!(ids(&page.expect("root")), ["300"]);

        // Deleted, or not the message of this thread.
        let (mock, api) = super::super::tests::mock().await;
        for message in [
            Value::Null,
            said("101", 300, USER, json!({})),
            said(ROOM, 299, USER, json!({})),
        ] {
            list(&mock, "300", "limit=3", json!([starter(message)]));
        }
        for _ in 0..3 {
            let page = read(&c, &api, thread(ROOM, "300"), &query("thread")).await;
            let page = page.expect("page");
            assert!(page.messages.is_empty() && page.partial);
        }
    }

    #[tokio::test]
    async fn one_message_is_read_with_or_without_its_neighbors() {
        let (mock, api) = mock().await;
        let c = connection();
        let text = |id| said(ROOM, id, USER, json!({}));
        let message = async |id: &str| read(&c, &api, room(ROOM), &about("message", id, 1)).await;
        list(&mock, ROOM, "limit=1&after=202", json!([text(203)]));
        assert_eq!(ids(&message("203").await.expect("message")), ["203"]);
        // Deleted, so Discord has only the one after it; or nothing at all.
        list(&mock, ROOM, "limit=1&after=203", json!([text(205)]));
        list(&mock, ROOM, "limit=1&after=205", json!([]));
        for gone in ["204", "206", "0", "x"] {
            assert_eq!(message(gone).await.err(), Some(Fault::Invalid), "{gone}");
        }

        // An even limit gets one message more.
        let found: Vec<_> = (201..=205).rev().map(text).collect();
        list(&mock, ROOM, "limit=4&around=203", json!(found));
        let near = about("around", "203", 4);
        let page = read(&c, &api, room(ROOM), &near).await.expect("around");
        assert_eq!(ids(&page), ["201", "202", "203", "204"]);
        assert_eq!(page.next_cursor, None);

        let joined = said(ROOM, 203, USER, json!({"type": 7}));
        let found = json!([text(204), joined, text(202)]);
        list(&mock, ROOM, "limit=3&around=203", found);
        let event = read(&c, &api, room(ROOM), &about("around", "203", 3)).await;
        assert_eq!(event.err(), Some(Fault::Invalid), "nobody wrote it");
    }

    #[tokio::test]
    async fn alerts_keep_their_embeds_and_say_what_posted_them() {
        let (mock, api) = mock().await;
        let alert = json!({
            "content": "", "webhook_id": "56", "author": {"id": "56", "bot": true},
            "embeds": [
                {"type": "rich", "title": "TypeError", "footer": {"text": "SHOP-1"}},
                {"type": "link", "title": "Preview of another page"},
            ],
        });
        let own = json!({"webhook_id": "57", "application_id": BOT, "author": {"id": "57"}});
        // What the bot posted itself, as components.
        let status = json!({
            "content": "", "author": {"id": BOT, "bot": true}, "flags": 1 << 15,
            "components": [{"type": 17, "components": [{"type": 10, "content": "All good"}]}],
        });
        let found = json!([
            said(ROOM, 202, "57", own),
            said(ROOM, 201, "56", alert),
            said(ROOM, 200, BOT, status),
        ]);
        list(&mock, ROOM, "limit=4", found);
        let mut q = query("history");
        q.limit = 3;
        let page = read(&connection(), &api, room(ROOM), &q).await;
        let page = page.expect("page");
        assert_eq!(
            ids(&page),
            ["200", "201"],
            "not a webhook of the bot itself"
        );
        assert_eq!(page.messages[0].text, "All good");
        let alert = &page.messages[1];
        assert_eq!(alert.text, "TypeError\nSHOP-1");
        assert!(alert.webhook && !alert.bot);
    }

    #[tokio::test]
    async fn roles_are_asked_for_once_and_only_where_they_decide() {
        let (mock, api) = mock().await;
        let channel = json!({"id": "160", "type": 0, "guild_id": "1"});
        mock.answer("GET /channels/160", 200, channel);
        let mut c = connection();
        c.config.rooms.push("160".into());
        let member = json!({"user": {"id": "8"}, "roles": [ROLE]});
        mock.answer("GET /guilds/1/members/8", 200, member);
        let bot = json!({"author": {"id": "55", "bot": true}});
        let found = json!([
            said("160", 206, "8", json!({})),
            // Left the server.
            said("160", 205, "9", json!({})),
            said("160", 204, "8", json!({})),
            said("160", 203, USER, json!({})),
            said("160", 202, "55", bot),
            said("160", 201, BOT, json!({"author": {"id": BOT, "bot": true}})),
        ]);
        list(&mock, "160", "limit=7", found);
        let mut q = query("history");
        q.limit = 6;
        let page = read(&c, &api, room("160"), &q).await.expect("page");
        let roles: Vec<_> = page
            .messages
            .iter()
            .map(|entry| entry.roles.as_deref())
            .collect();
        let known = [ROLE.to_owned()];
        let known = Some(&known[..]);
        assert_eq!(roles, [None, None, None, known, None, known]);
        let mut asked = mock.names().split_off(2);
        asked.sort_unstable();
        assert_eq!(
            asked,
            ["GET /guilds/1/members/8", "GET /guilds/1/members/9"]
        );
    }

    #[tokio::test]
    async fn no_messages_at_all_may_be_a_missing_permission() {
        let (mock, api) = mock().await;
        list(&mock, ROOM, "limit=3", json!([]));
        let page = read(&connection(), &api, room(ROOM), &query("history")).await;
        let page = page.expect("page");
        assert!(page.partial && page.messages.is_empty() && page.next_cursor.is_none());
    }
}
