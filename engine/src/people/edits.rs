//! Editing and deleting posts of a friend or group chat, and reacting to them.
//!
//! Each is an entry of the room like any other ([`EDIT`], [`DELETE`],
//! [`REACT`]) with a number of its own, so every server applies them in the same
//! order and none overwrites what was posted. Its `of` names the post, of one
//! message to several bots the first entry.
//!
//! Whoever reads the document asks [`Latest`] what a post says now: the text of
//! its newest edit, or nothing once it is deleted. What pages get of a document
//! goes through [`redact`]. The log has the same in `chat/posts.rs`, where
//! deleting takes the rows out of every view (`people/log.rs`). The document keeps
//! what was deleted, since the numbers are the places in it; a server that never
//! had it gets [`DELETED`] in its place ([`withheld`]).

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use super::{MAX_TEXT, Message, Receipt, Timeline, check_text, heads, local, log, policy};
use crate::Fault;
use crate::http::AppState;

/// What every server in a room must support for these.
pub(crate) const FEATURE: &str = "edits";
pub(super) const EDIT: &str = "edit";
pub(super) const DELETE: &str = "delete";
pub(super) const REACT: &str = "react";
/// All there are; the app offers the same.
const EMOJI: [&str; croffle_proto::MAX_POST_REACTIONS] =
    ["👍", "👎", "❤️", "😂", "😮", "😢", "🎉", "🙏"];
/// Most edits and reactions of one person to one post. Every one is an entry
/// that all copies of the room keep.
const MAX_CHANGES: usize = 64;
/// Stands for a deleted text where a text is needed.
pub(super) const DELETED: &str = "[deleted message]";

/// Whether `msg` changes a post instead of being one.
pub(super) fn is_change(msg: &Message) -> bool {
    matches!(msg.kind.as_str(), EDIT | DELETE | REACT)
}

/// The place of the first entry of the message that the one at `at` belongs to.
pub(super) fn first(messages: &[Message], at: usize) -> usize {
    let batch = messages[at].batch.as_deref();
    if batch.is_none() {
        return at;
    }
    let same = |message: &&Message| message.batch.as_deref() == batch;
    at - messages[..at].iter().rev().take_while(same).count()
}

/// The rules for a change of `room`. `prior` finds an entry before it with its
/// place, and `earlier` are the changes of the same post before it. `present`
/// is whether its author has to be there now.
pub(super) fn check<'a>(
    room: &Timeline,
    msg: &Message,
    present: bool,
    prior: impl Fn(&str) -> Option<(usize, &'a Message)>,
    earlier: impl Iterator<Item = &'a Message>,
) -> Result<(), Fault> {
    let of = msg.of.as_deref().ok_or(Fault::Invalid)?;
    if !policy::valid_id(&msg.id)
        || msg.target.is_some()
        || msg.target_bot.is_some()
        || msg.reply_to.is_some()
        || msg.author_bot.is_some()
        || msg.via_bot
        || msg.batch.is_some()
        || msg.quote.is_some()
        || msg.files.is_some()
        || !policy::dated(msg)
    {
        return Err(Fault::Invalid);
    }
    let author = room
        .members
        .iter()
        .find(|member| member.id == msg.author)
        .ok_or(Fault::Forbidden)?;
    // The owner of an asked bot does not see a private exchange with it.
    if (present && author.left_after.is_some()) || (room.direct && author.has_bots()) {
        return Err(Fault::Forbidden);
    }
    let (at, post) = prior(of).ok_or(Fault::Invalid)?;
    if first(&room.messages, at) != at {
        return Err(Fault::Invalid);
    }
    let own = post.author == msg.author;
    let kind = post.kind.as_str();
    let allowed = match msg.kind.as_str() {
        EDIT => {
            if !msg.text.is_empty() || post.files.is_none() {
                check_text(&msg.text, MAX_TEXT)?;
            }
            own && !post.via_bot && matches!(kind, "message" | "decision")
        }
        // What the bot of the author wrote as well.
        DELETE => own && matches!(kind, "message" | "reply" | "decision"),
        REACT => matches!(kind, "message" | "reply" | "offer" | "decision"),
        _ => return Err(Fault::Invalid),
    };
    let reacts = msg.kind == REACT;
    if msg.emoji.is_some() != reacts
        || msg.on.is_some() != reacts
        || (msg.kind != EDIT && !msg.text.is_empty())
        || msg
            .emoji
            .as_deref()
            .is_some_and(|emoji| !EMOJI.contains(&emoji))
    {
        return Err(Fault::Invalid);
    }
    if !allowed {
        return Err(Fault::Forbidden);
    }
    let mut count = 0;
    let mut on = false;
    for change in earlier {
        if change.kind == DELETE {
            return Err(Fault::Conflict);
        }
        if change.author == msg.author {
            count += 1;
            if reacts && change.emoji == msg.emoji {
                on = change.on == Some(true);
            }
        }
    }
    if reacts && msg.on == Some(on) {
        return Err(Fault::Conflict);
    }
    if msg.kind != DELETE && count >= MAX_CHANGES {
        return Err(Fault::Limited);
    }
    Ok(())
}

/// What the posts of a document say now.
#[derive(Default)]
pub(super) struct Latest<'a> {
    /// By the ID of the post, or of the first entry of one to several bots.
    texts: HashMap<&'a str, &'a str>,
    deleted: HashSet<&'a str>,
    /// The first entry of each message to several bots.
    batches: HashMap<&'a str, &'a str>,
}

impl<'a> Latest<'a> {
    pub(super) fn of(messages: &'a [Message]) -> Self {
        let mut latest = Self::default();
        for change in messages {
            let Some(of) = change.of.as_deref() else {
                continue;
            };
            match change.kind.as_str() {
                EDIT => {
                    latest.texts.insert(of, &change.text);
                }
                DELETE => {
                    latest.deleted.insert(of);
                }
                _ => {}
            }
        }
        if !latest.unchanged() {
            for message in messages {
                if let Some(batch) = message.batch.as_deref() {
                    latest.batches.entry(batch).or_insert(&message.id);
                }
            }
        }
        latest
    }

    fn unchanged(&self) -> bool {
        self.texts.is_empty() && self.deleted.is_empty()
    }

    /// The post that `message` is an entry of, or changes.
    fn post<'b>(&'b self, message: &'b Message) -> &'b str {
        let batch = message.batch.as_deref();
        batch
            .and_then(|batch| self.batches.get(batch).copied())
            .or(message.of.as_deref())
            .unwrap_or(&message.id)
    }

    /// Whether `message` is a deleted post or was a change of one.
    pub(super) fn deleted(&self, message: &Message) -> bool {
        !self.deleted.is_empty()
            && message.kind != DELETE
            && self.deleted.contains(self.post(message))
    }

    /// The text of the post `message`, or [`DELETED`]. An entry that changes
    /// one has none: what it says is for the post alone.
    pub(super) fn text<'b>(&'b self, message: &'b Message) -> &'b str {
        if is_change(message) {
            return "";
        }
        if self.deleted(message) {
            return DELETED;
        }
        if self.texts.is_empty() {
            return &message.text;
        }
        let edited = self.texts.get(self.post(message));
        edited.map_or(message.text.as_str(), |text| text)
    }

    /// The post `message` as a bot may read it; `None` for a deleted one and
    /// for an entry that only changes another.
    pub(super) fn show(&self, message: &Message) -> Option<Message> {
        if is_change(message) || self.deleted(message) {
            return None;
        }
        Some(Message {
            text: self.text(message).to_owned(),
            ..message.clone()
        })
    }
}

/// Makes `messages` what a page may have of them, each in its place: posts with
/// their latest text, deleted ones and the edits themselves with none.
pub(super) fn redact(messages: &mut [Message]) {
    let latest = Latest::of(messages);
    if latest.unchanged() {
        return;
    }
    let changed: Vec<(usize, String, bool)> = messages
        .iter()
        .enumerate()
        .filter_map(|(at, message)| {
            let deleted = latest.deleted(message);
            let text = if deleted { "" } else { latest.text(message) };
            (deleted || text != message.text).then(|| (at, text.to_owned(), deleted))
        })
        .collect();
    for (at, text, deleted) in changed {
        messages[at].text = text;
        if deleted {
            messages[at].files = None;
        }
    }
}

/// The entries `at` to `end` of a room for a server that never had them:
/// without what was deleted by now.
pub(super) fn withheld(messages: &[Message], at: usize, end: usize) -> Option<Cow<'_, [Message]>> {
    let page = messages.get(at..end)?;
    let latest = Latest::of(messages);
    if !page.iter().any(|message| latest.deleted(message)) {
        return Some(Cow::Borrowed(page));
    }
    let without = |message: &Message| {
        let mut message = message.clone();
        if latest.deleted(&message) && message.kind != REACT {
            DELETED.clone_into(&mut message.text);
            message.files = None;
        }
        message
    };
    Some(Cow::Owned(page.iter().map(without).collect()))
}

/// What a person does with a post.
pub(super) enum Change {
    Edit(String),
    Delete,
    React { emoji: String, on: bool },
}

/// Posts `change` of `post` in `room`, unless it is that way already. The room
/// lock decides about everything again.
pub(super) async fn change(
    state: &AppState,
    device: i64,
    room: &str,
    post: &str,
    change: Change,
) -> Result<Receipt, Fault> {
    // Only what is read from the log can show it.
    if !log::in_log(state.accounts.control()).await? {
        return Err(Fault::Invalid);
    }
    let owner = local(state, room).await?;
    if owner.local_policy.is_none() {
        return Err(Fault::Forbidden);
    }
    if let Some(people) = heads::without(state.accounts.control(), &owner, FEATURE).await? {
        return Ok(Receipt::Outdated {
            error: "old_server",
            people,
        });
    }
    let messages = &owner.room.messages;
    let at = messages
        .iter()
        .position(|message| message.id == post)
        .ok_or(Fault::Invalid)?;
    let post = &messages[first(messages, at)];
    let latest = Latest::of(messages);
    let mut entry = Message::question(owner.me.clone(), None, String::new(), false)?;
    entry.of = Some(post.id.clone());
    let done = match change {
        Change::Edit(text) => {
            EDIT.clone_into(&mut entry.kind);
            let same = !latest.deleted(post) && latest.text(post) == text;
            entry.text = text;
            same
        }
        Change::Delete => {
            DELETE.clone_into(&mut entry.kind);
            latest.deleted(post)
        }
        Change::React { emoji, on } => {
            REACT.clone_into(&mut entry.kind);
            let last = messages.iter().rfind(|message| {
                message.of == entry.of
                    && message.author == owner.me
                    && message.emoji.as_ref() == Some(&emoji)
            });
            let same = last.is_some_and(|message| message.on == Some(true)) == on;
            entry.emoji = Some(emoji);
            entry.on = Some(on);
            same
        }
    };
    if !done {
        super::transport::post_by(state, room, entry, device).await?;
    }
    Ok(Receipt::Done {})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, kind: &str, text: &str) -> Message {
        let message = Message::question("a".repeat(32), None, text.into(), false);
        Message {
            id: id.into(),
            kind: kind.into(),
            ..message.expect("message")
        }
    }

    fn change(kind: &str, of: &str, text: &str) -> Message {
        Message {
            of: Some(of.into()),
            ..entry("change", kind, text)
        }
    }

    #[test]
    fn no_entry_of_a_page_has_a_text_that_was_replaced_or_deleted() {
        let texts = |mut messages: Vec<Message>| {
            redact(&mut messages);
            let texts: Vec<String> = messages.into_iter().map(|m| m.text).collect();
            texts
        };
        let asked = |id: &str| Message {
            batch: Some("both".into()),
            ..entry(id, "message", "First")
        };
        let mut messages = vec![
            asked("1"),
            asked("2"),
            entry("3", "message", "Other"),
            change(EDIT, "1", "Second"),
            change(REACT, "1", ""),
            change(EDIT, "1", "Third"),
            change(REACT, "3", ""),
        ];
        assert_eq!(
            texts(messages.clone()),
            ["Third", "Third", "Other", "", "", "", ""]
        );
        messages.push(change(DELETE, "1", ""));
        assert_eq!(
            texts(messages.clone()),
            ["", "", "Other", "", "", "", "", ""]
        );
        // A server that joins later gets the entries, but none of the texts.
        let sent = withheld(&messages, 0, messages.len()).expect("page");
        let sent: Vec<&str> = sent.iter().map(|m| m.text.as_str()).collect();
        assert_eq!(
            sent,
            [DELETED, DELETED, "Other", DELETED, "", DELETED, "", ""]
        );
    }
}
