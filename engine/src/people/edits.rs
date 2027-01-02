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
/// Arbitrary Unicode emoji and explicitly identified bot reactions.
pub(crate) const REACTIONS: &str = "reactions";
pub(super) const EDIT: &str = "edit";
pub(super) const DELETE: &str = "delete";
pub(super) const REACT: &str = "react";
/// The fixed set understood by servers that only advertise [`FEATURE`].
const LEGACY_EMOJI: [&str; 8] = ["👍", "👎", "❤️", "😂", "😮", "😢", "🎉", "🙏"];

pub(super) fn legacy_emoji(emoji: &str) -> bool {
    LEGACY_EMOJI.contains(&emoji)
}

pub(super) fn needs_reactions(msg: &Message) -> bool {
    msg.kind == REACT
        && (msg.author_bot.is_some()
            || msg
                .emoji
                .as_deref()
                .is_some_and(|emoji| !legacy_emoji(emoji)))
}

/// The timeline names a singleton bot only by its label. Directory seats
/// supply its exact ID; earlier memberships already carry explicit IDs.
pub(super) fn check_seats(
    room: &Timeline,
    messages: &[Message],
    seats: &[(String, Vec<i64>)],
    from: usize,
) -> Result<(), Fault> {
    for (offset, message) in messages.iter().enumerate() {
        if message.kind != REACT || !message.via_bot {
            continue;
        }
        let member = room
            .members
            .iter()
            .find(|m| m.id == message.author)
            .ok_or(Fault::Forbidden)?;
        if from + offset >= member.joined_after && member.bot.is_some() {
            let bot = message.author_bot.ok_or(Fault::Invalid)?;
            if !seats
                .iter()
                .any(|(owner, bots)| *owner == message.author && bots.contains(&bot))
            {
                return Err(Fault::Forbidden);
            }
        }
    }
    Ok(())
}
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
/// is whether its author has to be there now. `false` is a valid reaction
/// request whose actor/emoji pair already has the requested state.
pub(super) fn check<'a>(
    room: &Timeline,
    msg: &Message,
    present: bool,
    position: usize,
    prior: impl Fn(&str) -> Option<(usize, &'a Message)>,
    earlier: impl Iterator<Item = &'a Message>,
) -> Result<bool, Fault> {
    let of = msg.of.as_deref().ok_or(Fault::Invalid)?;
    if !policy::valid_id(&msg.id)
        || msg.target.is_some()
        || msg.target_bot.is_some()
        || msg.reply_to.is_some()
        || (msg.kind != REACT && (msg.author_bot.is_some() || msg.via_bot))
        || (msg.kind == REACT && (msg.via_bot != msg.author_bot.is_some()))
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
    if (present && author.left_after.is_some())
        || (room.direct && author.has_bots() && !msg.via_bot)
    {
        return Err(Fault::Forbidden);
    }
    let (at, post) = prior(of).ok_or(Fault::Invalid)?;
    let at = at.checked_sub(room.past).ok_or(Fault::Invalid)?;
    if room.messages.get(at).is_none() || first(&room.messages, at) != at {
        return Err(Fault::Invalid);
    }
    if msg.kind == REACT && msg.via_bot {
        policy::reaction_bot(author, msg.author_bot, position)?;
        if room.direct {
            let mut question = post;
            while let Some(parent) = question.reply_to.as_deref() {
                question = prior(parent).ok_or(Fault::Invalid)?.1;
            }
            if question.target.as_deref() != Some(msg.author.as_str())
                || question
                    .target_bot
                    .is_some_and(|bot| Some(bot) != msg.author_bot)
            {
                return Err(Fault::Forbidden);
            }
        }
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
            .is_some_and(|emoji| !crate::events::reactions::valid_emoji(emoji))
    {
        return Err(Fault::Invalid);
    }
    if !allowed {
        return Err(Fault::Forbidden);
    }
    let mut count = 0;
    let mut active = HashSet::new();
    for change in earlier {
        if change.kind == DELETE {
            return Err(Fault::Conflict);
        }
        if change.author == msg.author && change.author_bot == msg.author_bot {
            count += 1;
        }
        if reacts && change.kind == REACT {
            let emoji = change.emoji.as_deref().ok_or(Fault::Invalid)?;
            let pair = (change.author.as_str(), change.author_bot, emoji);
            if change.on == Some(true) {
                active.insert(pair);
            } else {
                active.remove(&pair);
            }
        }
    }
    if reacts {
        let emoji = msg.emoji.as_deref().ok_or(Fault::Invalid)?;
        let pair = (msg.author.as_str(), msg.author_bot, emoji);
        if msg.on == Some(active.contains(&pair)) {
            return Ok(false);
        }
        if msg.on == Some(true) {
            let own = active
                .iter()
                .filter(|(owner, bot, _)| *owner == msg.author && *bot == msg.author_bot)
                .count();
            let distinct: HashSet<&str> = active.iter().map(|(_, _, emoji)| *emoji).collect();
            if own >= crate::events::reactions::PER_ACTOR
                || active.len() >= croffle_proto::MAX_REACTORS
                || (!distinct.contains(emoji)
                    && distinct.len() >= croffle_proto::MAX_POST_REACTIONS)
            {
                return Err(Fault::Limited);
            }
        }
    }
    if msg.kind != DELETE && count >= MAX_CHANGES {
        return Err(Fault::Limited);
    }
    Ok(true)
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
    /// for an entry that only changes another. Only this derived view decodes
    /// chat labels; the stored post, its edits and federation proofs stay exact.
    pub(super) fn show(&self, message: &Message) -> Option<Message> {
        if is_change(message) || self.deleted(message) {
            return None;
        }
        Some(Message {
            text: croffle_engine_core::text::chat_links::titles(self.text(message)).into_owned(),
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
    if owner.local_policy.is_none() || owner.room.status != "active" {
        return Err(Fault::Forbidden);
    }
    let feature = match &change {
        Change::React { emoji, .. } => {
            if !crate::events::reactions::valid_emoji(emoji) {
                return Err(Fault::Invalid);
            }
            if LEGACY_EMOJI.contains(&emoji.as_str()) {
                FEATURE
            } else {
                REACTIONS
            }
        }
        _ => FEATURE,
    };
    if let Some(people) = heads::without(state.accounts.control(), &owner, feature).await? {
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
            entry.emoji = Some(emoji);
            entry.on = Some(on);
            // The workspace copy may lag publication. Only the room lock can
            // decide whether this request is already satisfied.
            return super::transport::post_by(state, room, entry, device)
                .await
                .map(|()| Receipt::Done {});
        }
    };
    let prior = |id: &str| {
        messages
            .iter()
            .enumerate()
            .find(|(_, message)| message.id == id)
    };
    let earlier = messages.iter().filter(|message| message.of == entry.of);
    let checked = check(
        &owner.room,
        &entry,
        true,
        owner.room.count(),
        prior,
        earlier,
    );
    if done {
        match checked {
            Ok(_) | Err(Fault::Limited) => {}
            Err(Fault::Conflict) if entry.kind == DELETE || !latest.deleted(post) => {}
            Err(error) => return Err(error),
        }
    } else {
        checked?;
        super::transport::post_by(state, room, entry, device).await?;
    }
    Ok(Receipt::Done {})
}

/// React as the exact bot running in this room, never as its owner.
pub async fn react_as_bot(
    state: &AppState,
    device: i64,
    room: &str,
    bot: i64,
    post: &str,
    emoji: &str,
    on: bool,
) -> Result<(), Fault> {
    if !crate::events::reactions::valid_emoji(emoji) || bot <= 0 {
        return Err(Fault::Invalid);
    }
    if !log::in_log(state.accounts.control()).await? {
        return Err(Fault::Invalid);
    }
    let owner = local(state, room).await?;
    if owner.local_policy.is_none() || owner.room.status != "active" {
        return Err(Fault::Forbidden);
    }
    super::transport::authorize_audience(state, &owner, bot).await?;
    if heads::without(state.accounts.control(), &owner, REACTIONS)
        .await?
        .is_some()
    {
        return Err(Fault::Forbidden);
    }
    let messages = &owner.room.messages;
    let at = messages
        .iter()
        .position(|message| message.id == post)
        .ok_or(Fault::Invalid)?;
    let post = &messages[first(messages, at)];
    let mut entry = Message::question(owner.me.clone(), None, String::new(), true)?;
    REACT.clone_into(&mut entry.kind);
    entry.author_bot = Some(bot);
    entry.of = Some(post.id.clone());
    entry.emoji = Some(emoji.to_owned());
    entry.on = Some(on);
    // The authoritative append validates this request and acknowledges a
    // satisfied pair under the same room/device locks as an actual change.
    super::transport::post_by(state, room, entry, device).await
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
    fn bot_views_decode_the_latest_label_once_without_changing_posts() {
        let original = entry("original", "message", "Old #[42:old]");
        let edited = "New #[42:%23%5B7:inner%5D] and #[9:%2540name] #[01:literal]";
        let messages = [original, change(EDIT, "original", edited)];
        let before = messages.clone();
        let latest = Latest::of(&messages);
        let shown = latest.show(&messages[0]).expect("visible edited post");
        assert_eq!(shown.text, "New ##[7:inner] and #%40name #[01:literal]");
        assert_eq!(latest.text(&messages[0]), edited);
        assert!(latest.show(&messages[1]).is_none());
        assert!(messages == before);

        let deleted = [
            messages[0].clone(),
            messages[1].clone(),
            change(DELETE, "original", ""),
        ];
        assert!(Latest::of(&deleted).show(&deleted[0]).is_none());

        let literal = entry("literal", "message", "#[2:a\nb] #[3:%40] #[4:%40x]");
        let shown = Latest::of(&[]).show(&literal).expect("literal text");
        assert_eq!(shown.text, "#[2:a\nb] #@ #@x");
        assert_eq!(literal.text, "#[2:a\nb] #[3:%40] #[4:%40x]");
    }

    fn reaction_room() -> Timeline {
        Timeline {
            id: "d".repeat(32),
            title: "Reactions".into(),
            direct: false,
            host: "a".repeat(32),
            status: "active".into(),
            members: vec![super::super::Member {
                id: "a".repeat(32),
                name: "Alice".into(),
                joined_after: 0,
                left_after: None,
                earlier: Vec::new(),
                bot: Some("Guide".into()),
                allow_bots: false,
                bots: Vec::new(),
            }],
            messages: vec![entry(&"b".repeat(32), "message", "Hello")],
            past: 0,
        }
    }

    fn reaction(owner: &str, bot: Option<i64>, emoji: &str, on: bool) -> Message {
        Message {
            id: "c".repeat(32),
            author: owner.into(),
            author_bot: bot,
            via_bot: bot.is_some(),
            of: Some("b".repeat(32)),
            emoji: Some(emoji.into()),
            on: Some(on),
            ..entry(&"c".repeat(32), REACT, "")
        }
    }

    fn accepts(room: &Timeline, message: &Message, earlier: &[Message]) -> Result<(), Fault> {
        check(
            room,
            message,
            true,
            room.count(),
            |id| {
                room.messages
                    .iter()
                    .enumerate()
                    .find(|(_, message)| message.id == id)
            },
            earlier.iter(),
        )
        .map(|_| ())
    }

    #[test]
    fn reaction_limits_count_active_pairs_and_each_bot_separately() {
        let room = reaction_room();
        let owner = "a".repeat(32);
        let mut earlier: Vec<Message> = LEGACY_EMOJI
            .iter()
            .map(|emoji| reaction(&owner, None, emoji, true))
            .collect();
        let extra = reaction(&owner, None, "🍩", true);
        assert_eq!(accepts(&room, &extra, &earlier), Err(Fault::Limited));
        assert_eq!(
            accepts(&room, &reaction(&owner, Some(7), "🍩", true), &earlier),
            Ok(())
        );
        let off = reaction(&owner, None, LEGACY_EMOJI[0], false);
        assert_eq!(accepts(&room, &off, &earlier), Ok(()));
        earlier.push(off);
        assert_eq!(accepts(&room, &extra, &earlier), Ok(()));
        // Removing one actor cannot remove another actor's same emoji.
        earlier.push(reaction(&owner, Some(7), "🍩", true));
        earlier.push(reaction(&owner, None, "🍩", true));
        assert_eq!(
            accepts(&room, &reaction(&owner, Some(7), "🍩", false), &earlier),
            Ok(())
        );
    }

    #[test]
    fn reaction_limits_bound_distinct_emoji_and_legacy_aggregate_pairs() {
        let room = reaction_room();
        let owner = "a".repeat(32);
        let emoji: Vec<String> = (0x1f300..=0x1faff)
            .filter_map(char::from_u32)
            .map(|c| c.to_string())
            .filter(|emoji| crate::events::reactions::valid_emoji(emoji))
            .take(croffle_proto::MAX_POST_REACTIONS + 1)
            .collect();
        assert_eq!(emoji.len(), croffle_proto::MAX_POST_REACTIONS + 1);
        let distinct: Vec<Message> = emoji[..croffle_proto::MAX_POST_REACTIONS]
            .iter()
            .enumerate()
            .map(|(i, emoji)| reaction(&format!("{:032x}", 1 + i / 8), None, emoji, true))
            .collect();
        assert_eq!(
            accepts(
                &room,
                &reaction(&owner, None, emoji.last().expect("extra"), true),
                &distinct
            ),
            Err(Fault::Limited)
        );
        assert_eq!(
            accepts(&room, &reaction(&owner, None, &emoji[0], true), &distinct),
            Ok(())
        );
        let pairs: Vec<Message> = (0..croffle_proto::MAX_REACTORS / LEGACY_EMOJI.len())
            .flat_map(|i| {
                LEGACY_EMOJI
                    .map(move |emoji| reaction(&format!("{:032x}", i + 1), None, emoji, true))
            })
            .collect();
        assert_eq!(
            accepts(
                &room,
                &reaction(&owner, None, LEGACY_EMOJI[0], true),
                &pairs
            ),
            Err(Fault::Limited)
        );
        let mut own_pairs = pairs;
        for message in &mut own_pairs[..LEGACY_EMOJI.len()] {
            owner.clone_into(&mut message.author);
        }
        assert_eq!(
            accepts(
                &room,
                &reaction(&owner, None, LEGACY_EMOJI[0], false),
                &own_pairs
            ),
            Ok(())
        );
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
