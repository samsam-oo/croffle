//! The host authenticates the author before appending. A guest replays the
//! same transitions on the host's snapshot before accepting it as an extension
//! of its own copy. None of these public messages grants local owner authority.

use std::collections::{HashMap, HashSet};

use croffle_proto::MAX_CREATED_AT_MS;

use super::{CANCEL, CONFIRM, Member, Message, Renamed, Timeline, check_text, edits, files};
use crate::Fault;

/// Most people in a room at once. With all of them on one engine,
/// 1,000 earlier posts and 20 new ones a second, everyone has 95 of 100 posts
/// within half a second (tests/chats/accounts/social/load.rs).
pub(crate) const MAX_MEMBERS: usize = 16;
/// The same where a server does not support [`LARGE`], and in a room of an
/// invitation code. There whoever left still counts, and so do their bots.
pub(super) const OLD_MEMBERS: usize = 8;
pub(super) const MAX_BOTS: usize = 8;
/// Most memberships a room ever has, counting those of whoever came back.
pub(super) const MAX_PERIODS: usize = 64;
/// What a server supports that knows several memberships of one person.
pub(crate) const REJOIN: &str = "rejoin";
/// The same for more than [`OLD_MEMBERS`] people.
pub(crate) const LARGE: &str = "large_rooms";
pub(super) const MAX_MESSAGES: usize = 256;
const MAX_TEXT: usize = 4096;
/// The kind of a room event, which nobody can answer.
pub(super) const NOTE: &str = "note";
// check_text excludes controls other than tab, CR and LF. JSON can therefore
// at most double the text, leaving 128 KiB for the roster, IDs and framing.
const MAX_TOTAL_TEXT: usize = 448 * 1024;

pub(crate) fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub(crate) fn label(text: &str, max: usize) -> Result<(), Fault> {
    check_text(text, max)?;
    if text.chars().any(char::is_control) {
        return Err(Fault::Invalid);
    }
    Ok(())
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Scope {
    Exchange,
    LocalPost,
    // Earlier posts can involve people who have since left.
    LocalHistory,
}

fn bot_name(name: &str) -> Result<(), Fault> {
    // Local bot names are limited in Unicode scalar values, not bytes.
    label(name, 64 * 4)?;
    if name.chars().count() > 64 {
        return Err(Fault::Invalid);
    }
    Ok(())
}

// Directory order determines the host, not who asked. Exactly one member
// supplies all answering bots; the other is the only possible requester.
fn direct_audience(room: &Timeline, scope: Scope) -> Result<(), Fault> {
    if room.direct
        && (scope == Scope::Exchange
            || !matches!(room.members.as_slice(), [a, b]
                if a.has_bots() != b.has_bots()))
    {
        return Err(Fault::Invalid);
    }
    Ok(())
}

fn audience(room: &Timeline, scope: Scope) -> Result<(), Fault> {
    direct_audience(room, scope)?;
    let active = room.members.iter().filter(|m| m.left_after.is_none());
    let (people, seats) = if scope == Scope::Exchange {
        (OLD_MEMBERS, OLD_MEMBERS)
    } else {
        (MAX_MEMBERS, MAX_PERIODS)
    };
    if !valid_id(&room.id)
        || active.count() > people
        || !(1..=seats).contains(
            &room
                .members
                .iter()
                .map(|m| 1 + m.earlier.len())
                .sum::<usize>(),
        )
        || room.members[0].id != room.host
    {
        return Err(Fault::Invalid);
    }
    label(&room.title, 120)?;
    let mut bots = 0;
    for (index, member) in room.members.iter().enumerate() {
        if !valid_id(&member.id)
            || member.joined_after > room.count()
            || (member.joined_after != 0 && (room.direct || scope == Scope::Exchange))
            || member.left_after.is_some_and(|end| {
                scope == Scope::Exchange
                    || room.direct
                    || end < member.joined_after
                    || end > room.count()
            })
            || (!member.earlier.is_empty() && (room.direct || scope == Scope::Exchange))
            || room.members[..index].iter().any(|m| m.id == member.id)
            || (member.allow_bots && (room.direct || member.bot.is_none()))
        {
            return Err(Fault::Invalid);
        }
        label(&member.name, 80)?;
        former(member)?;
        let own = usize::from(member.bot.is_some()) + member.bots.len();
        if member.left_after.is_none() {
            bots += own;
        }
        if own.max(bots) > MAX_BOTS {
            return Err(Fault::Invalid);
        }
        if !member.bots.is_empty() {
            if scope == Scope::Exchange || member.bot.is_some() || member.bots.len() < 2 {
                return Err(Fault::Invalid);
            }
            let mut previous = 0;
            for bot in &member.bots {
                if bot.id <= previous || (room.direct && bot.allow_bots) {
                    return Err(Fault::Invalid);
                }
                bot_name(&bot.name)?;
                previous = bot.id;
            }
        } else if let Some(bot) = &member.bot {
            bot_name(bot)?;
        }
    }
    Ok(())
}

/// The earlier memberships of one person come one after the other, before the
/// present one.
pub(super) fn former(member: &Member) -> Result<(), Fault> {
    let mut end = 0;
    for period in &member.earlier {
        if period.joined_after < end
            || period.left_after < period.joined_after
            || period.bots.len() > MAX_BOTS
        {
            return Err(Fault::Invalid);
        }
        end = period.left_after;
        let mut previous = 0;
        for bot in &period.bots {
            if bot.id <= previous || bot.allow_bots {
                return Err(Fault::Invalid);
            }
            bot_name(&bot.name)?;
            previous = bot.id;
        }
    }
    if end > member.joined_after {
        return Err(Fault::Invalid);
    }
    Ok(())
}

/// What every server must support that keeps a room with `members`.
pub(super) fn needed(members: &[Member]) -> impl Iterator<Item = &'static str> {
    let bots = members
        .iter()
        .map(|m| usize::from(m.bot.is_some()) + m.bots.len())
        .sum();
    let returned = members.iter().any(|m| !m.earlier.is_empty());
    (returned.then_some(REJOIN).into_iter()).chain(large(members.len(), bots))
}

/// The same for the number of people who are or were there, and their bots.
pub(super) fn large(people: usize, bots: usize) -> Option<&'static str> {
    (people > OLD_MEMBERS || bots > MAX_BOTS).then_some(LARGE)
}

// Never interpret an omitted selector as the first bot of a multi-bot owner.
fn check_bot(member: &Member, id: Option<i64>, at: usize) -> Result<(), Fault> {
    let then = member
        .earlier
        .iter()
        .find(|period| (period.joined_after..period.left_after).contains(&at));
    if let Some(period) = then {
        return match id {
            Some(id) if period.bots.iter().any(|bot| bot.id == id) => Ok(()),
            _ => Err(Fault::Invalid),
        };
    }
    match id {
        Some(id) if member.bots.iter().any(|bot| bot.id == id) => Ok(()),
        Some(_) => Err(Fault::Invalid),
        None if member.bot.is_some() => Ok(()),
        None if member.bots.is_empty() => Err(Fault::Forbidden),
        None => Err(Fault::Invalid),
    }
}

/// Reaction entries always name their bot, even for a single-bot seat. Its
/// exact singleton ID is checked against directory seats by the transport.
pub(super) fn reaction_bot(member: &Member, id: Option<i64>, at: usize) -> Result<(), Fault> {
    if member.bot.is_some() && at >= member.joined_after && id.is_some_and(|id| id > 0) {
        return Ok(());
    }
    check_bot(member, id, at)
}

fn sender(
    room: &Timeline,
    author: &str,
    target: Option<&str>,
    via_bot: bool,
    author_bot: Option<i64>,
    target_bot: Option<i64>,
    (scope, at): (Scope, usize),
) -> Result<(), Fault> {
    if (!via_bot && author_bot.is_some())
        || (scope == Scope::Exchange && (author_bot.is_some() || target_bot.is_some()))
    {
        return Err(Fault::Invalid);
    }
    if room.direct && (via_bot || target.is_none() || target == Some(author)) {
        return Err(Fault::Forbidden);
    }
    let members = &room.members;
    let from = members
        .iter()
        .find(|m| m.id == author)
        .ok_or(Fault::Forbidden)?;
    if scope == Scope::LocalPost && from.left_after.is_some() {
        return Err(Fault::Forbidden);
    }
    let Some(target) = target else {
        return if via_bot || target_bot.is_some() {
            Err(Fault::Invalid)
        } else {
            Ok(())
        };
    };
    let to = members
        .iter()
        .find(|m| m.id == target)
        .ok_or(Fault::Invalid)?;
    if scope == Scope::LocalPost && to.left_after.is_some() {
        return Err(Fault::Forbidden);
    }
    if author == target && (scope == Scope::Exchange || via_bot) {
        return Err(Fault::Forbidden);
    }
    check_bot(to, target_bot, at)?;
    if via_bot {
        check_bot(from, author_bot, at)?;
        if scope == Scope::Exchange && !to.allow_bots {
            return Err(Fault::Forbidden);
        }
    }
    Ok(())
}

/// An invitation exchange has a fixed snapshot budget. Each question
/// reserves its longest continuation (offer, confirm, decision).
/// An immediate reply or cancellation also releases the rest of the chain.
#[derive(Default)]
struct Usage {
    slots: usize,
    bytes: usize,
}

impl Usage {
    fn start(&mut self, addressed: bool, bytes: usize) -> Result<(), Fault> {
        let reserve = if addressed { 3 } else { 0 };
        self.slots += 1 + reserve;
        self.bytes += bytes + reserve * MAX_TEXT;
        if self.slots > MAX_MESSAGES || self.bytes > MAX_TOTAL_TEXT {
            return Err(Fault::Limited);
        }
        Ok(())
    }

    // Only after checking the transition and uniqueness against the prefix.
    fn record(&mut self, msg: &Message) -> Result<(), Fault> {
        let release = match msg.kind.as_str() {
            "message" => return self.start(msg.target.is_some(), msg.text.len()),
            "reply" => 2,
            "cancel" => 1,
            _ => 0,
        };
        self.slots -= release;
        self.bytes -= (1 + release) * MAX_TEXT - msg.text.len();
        Ok(())
    }
}

fn usage(room: &Timeline) -> Result<Usage, Fault> {
    let mut usage = Usage::default();
    for msg in &room.messages {
        usage.record(msg)?;
    }
    Ok(usage)
}

/// Before spending a model call on a delegated question. The final append
/// checks the actual text and the then-current timeline again.
pub(super) fn can_address(
    room: &Timeline,
    author: &str,
    target: Option<&str>,
    via_bot: bool,
    author_bot: Option<i64>,
    target_bot: Option<i64>,
    local: bool,
) -> Result<(), Fault> {
    if room.status != "active" {
        return Err(Fault::Conflict);
    }
    let scope = if local {
        Scope::LocalPost
    } else {
        Scope::Exchange
    };
    direct_audience(room, scope)?;
    let at = room.count();
    sender(
        room,
        author,
        target,
        via_bot,
        author_bot,
        target_bot,
        (scope, at),
    )?;
    if !local {
        usage(room)?.start(target.is_some(), if via_bot { MAX_TEXT } else { 1 })?;
    }
    Ok(())
}

/// The one place that decides whether the additions to the first format enter
/// a room. `capable` says that every server in it takes them; an older one
/// would refuse the post and close the room. `files` says so for pictures and
/// files. `quote` is what the author's engine adds, `now` the time only the
/// ordering engine gives.
pub(super) fn equip(
    messages: &mut [Message],
    capable: bool,
    files: bool,
    quote: Option<&str>,
    now: Option<i64>,
) -> Result<(), Fault> {
    for msg in messages {
        if msg.files.is_some() && !(capable && files) {
            return Err(Fault::Forbidden);
        }
        if capable {
            if let Some(quote) = quote {
                msg.quote = Some(quote.to_owned());
            }
            msg.sent_at = now;
        } else if msg.kind == NOTE || msg.quote.is_some() || msg.sent_at.is_some() {
            return Err(Fault::Forbidden);
        }
    }
    Ok(())
}

/// Whether the time of `msg`, if any, is one a page can show.
pub(super) fn dated(msg: &Message) -> bool {
    msg.sent_at
        .is_none_or(|at| (0..=MAX_CREATED_AT_MS).contains(&at))
}

/// Anyone who can write in a room can rename it, never a bot.
fn note(room: &Timeline, msg: &Message, scope: Scope) -> Result<(), Fault> {
    if msg.reply_to.is_some()
        || msg.target.is_some()
        || msg.target_bot.is_some()
        || msg.author_bot.is_some()
        || msg.via_bot
        || msg.batch.is_some()
        || msg.quote.is_some()
        || msg.files.is_some()
    {
        return Err(Fault::Invalid);
    }
    let author = room
        .members
        .iter()
        .find(|m| m.id == msg.author)
        .ok_or(Fault::Forbidden)?;
    if (scope == Scope::LocalPost && author.left_after.is_some())
        || (room.direct && author.has_bots())
    {
        return Err(Fault::Forbidden);
    }
    let Renamed { from, to } = serde_json::from_str(&msg.text).map_err(|_| Fault::Invalid)?;
    label(&from, 120)?;
    label(&to, 120)?;
    if from == to {
        return Err(Fault::Invalid);
    }
    if scope == Scope::LocalPost && from != room.title {
        return Err(Fault::Conflict);
    }
    Ok(())
}

/// Only an original message can address a bot. For subsequent steps the
/// exact parent determines both the next allowed kind and who can send it.
///
/// `at` is the place of `msg`, and `prior` finds an earlier one with its own.
fn transition<'a>(
    room: &Timeline,
    msg: &Message,
    scope: Scope,
    at: usize,
    prior: impl Fn(&str) -> Option<(usize, &'a Message)>,
) -> Result<(), Fault> {
    if !valid_id(&msg.id)
        || (scope == Scope::Exchange
            && (msg.batch.is_some()
                || msg.quote.is_some()
                || msg.sent_at.is_some()
                || msg.files.is_some()))
        || msg.of.is_some()
        || msg.emoji.is_some()
        || msg.on.is_some()
        || !dated(msg)
    {
        return Err(Fault::Invalid);
    }
    // The rest of a batch repeats a text that may be empty beside files.
    if !msg.text.is_empty() || (msg.files.is_none() && msg.batch.is_none()) {
        check_text(&msg.text, MAX_TEXT)?;
    }
    if msg.kind == NOTE && scope != Scope::Exchange {
        return note(room, msg, scope);
    }
    if let Some(files) = &msg.files {
        if msg.kind != "message" || msg.via_bot {
            return Err(Fault::Invalid);
        }
        files::check(&msg.text, files)?;
    }
    // Only a person answers a post by naming it.
    if let Some(quote) = &msg.quote
        && (msg.kind != "message"
            || msg.via_bot
            || prior(quote).is_none_or(|(_, post)| post.kind == NOTE || edits::is_change(post)))
    {
        return Err(Fault::Invalid);
    }
    let Some(parent_id) = &msg.reply_to else {
        if msg.kind != "message" {
            return Err(Fault::Invalid);
        }
        return sender(
            room,
            &msg.author,
            msg.target.as_deref(),
            msg.via_bot,
            msg.author_bot,
            msg.target_bot,
            (scope, at),
        );
    };
    if msg.target.is_some()
        || msg.target_bot.is_some()
        || msg.batch.is_some()
        || (!msg.via_bot && msg.author_bot.is_some())
    {
        return Err(Fault::Invalid);
    }
    let (asked, parent) = prior(parent_id).ok_or(Fault::Invalid)?;
    // Leaving ends what is open, also for whoever comes back.
    if scope != Scope::Exchange
        && room
            .members
            .iter()
            .any(|m| (m.id == msg.author || m.id == parent.author) && !m.stayed(asked, at))
    {
        return Err(Fault::Forbidden);
    }
    let previous = || {
        let (_, message) = prior(parent.reply_to.as_deref()?)?;
        Some(message)
    };
    let allowed = match (parent.kind.as_str(), msg.kind.as_str()) {
        ("message", "offer" | "reply") => {
            msg.via_bot
                && parent.target.as_ref() == Some(&msg.author)
                && parent.target_bot == msg.author_bot
        }
        ("offer", "confirm" | "cancel") => {
            !msg.via_bot
                && previous().is_some_and(|question| question.author == msg.author)
                && msg.text
                    == if msg.kind == "confirm" {
                        CONFIRM
                    } else {
                        CANCEL
                    }
        }
        ("confirm", "decision") => previous().is_some_and(|offer| {
            offer.author == msg.author && (!msg.via_bot || offer.author_bot == msg.author_bot)
        }),
        _ => return Err(Fault::Invalid),
    };
    if !allowed {
        return Err(Fault::Forbidden);
    }
    Ok(())
}

/// The place of the question that `msg` answers or follows.
fn asked<'a>(
    msg: &'a Message,
    prior: impl Fn(&str) -> Option<(usize, &'a Message)>,
) -> Option<usize> {
    let (mut at, mut found) = prior(msg.reply_to.as_deref()?)?;
    while let Some(parent) = &found.reply_to {
        (at, found) = prior(parent)?;
    }
    Some(at)
}

/// Append to a known valid timeline. An identical retransmission acknowledges
/// the original post even after closure; it never adds another copy.
pub(super) fn append(room: &mut Timeline, msg: Message) -> Result<(), Fault> {
    append_one(room, msg, Scope::Exchange)
}

/// Whether the rules for `messages` need nothing before the latest messages
/// of the room, unless an ID repeats.
pub(super) fn recent(room: &Timeline, messages: &[Message], quote: Option<&str>) -> bool {
    messages.iter().all(|msg| {
        matches!(msg.kind.as_str(), "message" | NOTE)
            && msg.reply_to.is_none()
            && msg.files.is_none()
            && msg.of.is_none()
            && quote.or(msg.quote.as_deref()).is_none_or(|quoted| {
                let mut latest = room.messages.iter();
                latest.any(|m| m.id == quoted && m.reply_to.is_none() && m.batch.is_none())
            })
    })
}

pub(super) fn append_local(room: &mut Timeline, msg: Message) -> Result<(), Fault> {
    append_one(room, msg, Scope::LocalPost)
}

fn append_one(room: &mut Timeline, msg: Message, scope: Scope) -> Result<(), Fault> {
    direct_audience(room, scope)?;
    if msg.batch.is_some() {
        return Err(Fault::Invalid);
    }
    let prior = |id: &str| {
        let place = room.messages.iter().position(|m| m.id == id)?;
        Some((room.past + place, &room.messages[place]))
    };
    if let Some((_, first)) = prior(&msg.id) {
        // The author never sends the time the room got.
        let again = Message {
            sent_at: first.sent_at,
            ..msg
        };
        return if *first == again {
            Ok(())
        } else {
            Err(Fault::Conflict)
        };
    }
    if room.status != "active"
        || (msg.reply_to.is_some() && room.messages.iter().any(|m| m.reply_to == msg.reply_to))
    {
        return Err(Fault::Conflict);
    }
    let changes = |of: &str| {
        let of = of.to_owned();
        room.messages
            .iter()
            .filter(move |m| m.of.as_ref() == Some(&of))
    };
    if edits::is_change(&msg) && scope != Scope::Exchange {
        let earlier = changes(msg.of.as_deref().unwrap_or_default());
        if !edits::check(room, &msg, true, room.count(), prior, earlier)? {
            return Ok(());
        }
    } else {
        transition(room, &msg, scope, room.count(), prior)?;
        // Nobody hears more of a question that its author deleted.
        if let Some(at) = asked(&msg, prior) {
            let first = &room.messages[edits::first(&room.messages, at - room.past)];
            if changes(&first.id).any(|change| change.kind == edits::DELETE) {
                return Err(Fault::Conflict);
            }
        }
    }
    unshared(room.messages.iter().chain([&msg]))?;
    if scope == Scope::Exchange && msg.kind == "message" {
        usage(room)?.record(&msg)?;
    }
    room.messages.push(msg);
    retitle(room, room.messages.len() - 1);
    Ok(())
}

/// The ID of a file is all that names it in a room, so it has one content.
fn unshared<'a>(messages: impl Iterator<Item = &'a Message>) -> Result<(), Fault> {
    let mut seen = HashSet::new();
    let mut files = messages.flat_map(|msg| msg.files.iter().flatten());
    if files.all(|file| seen.insert(file.id.as_str())) {
        Ok(())
    } else {
        Err(Fault::Conflict)
    }
}

/// Whether anyone gave the room a name. It keeps that one whoever joins.
pub(super) fn noted(room: &Timeline) -> bool {
    room.messages.iter().any(|msg| msg.kind == NOTE)
}

/// Gives the room the name that the last note from message `at` on tells of.
pub(super) fn retitle(room: &mut Timeline, at: usize) {
    let named = room.messages[at..].iter().rfind(|msg| msg.kind == NOTE);
    if let Some(Renamed { to, .. }) = named.and_then(|msg| serde_json::from_str(&msg.text).ok()) {
        room.title = to;
    }
}

/// The UI collapses a batch to one public post. Never let that hide a
/// different text or speaker, or count the same bot twice.
fn batch_id(messages: &[Message]) -> Result<&str, Fault> {
    if !(2..=MAX_BOTS).contains(&messages.len()) {
        return Err(Fault::Invalid);
    }
    let first = &messages[0];
    let batch = first
        .batch
        .as_deref()
        .filter(|id| valid_id(id))
        .ok_or(Fault::Invalid)?;
    for (index, msg) in messages.iter().enumerate() {
        if msg.batch != first.batch
            || msg.author != first.author
            || msg.text != first.text
            || msg.quote != first.quote
            || msg.sent_at != first.sent_at
            || (index > 0 && msg.files.is_some())
            || (msg.text.is_empty() && first.files.is_none())
            || msg.via_bot
            || msg.target.is_none()
            || msg.reply_to.is_some()
            || messages[..index]
                .iter()
                .any(|other| other.target == msg.target && other.target_bot == msg.target_bot)
        {
            return Err(Fault::Invalid);
        }
    }
    Ok(batch)
}

pub(super) fn append_batch_local(room: &mut Timeline, messages: Vec<Message>) -> Result<(), Fault> {
    direct_audience(room, Scope::LocalPost)?;
    if room.status != "active" {
        return Err(Fault::Conflict);
    }
    let batch = batch_id(&messages)?;
    if room
        .messages
        .iter()
        .any(|m| m.batch.as_deref() == Some(batch))
    {
        return Err(Fault::Conflict);
    }
    for (index, msg) in messages.iter().enumerate() {
        if room
            .messages
            .iter()
            .chain(&messages[..index])
            .any(|m| m.id == msg.id)
        {
            return Err(Fault::Conflict);
        }
        transition(room, msg, Scope::LocalPost, room.count(), |id| {
            room.messages.iter().enumerate().find(|(_, m)| m.id == id)
        })?;
    }
    unshared(room.messages.iter().chain(&messages))?;
    room.messages.extend(messages);
    Ok(())
}

/// A closed room can retain its active history or have closed before start.
/// Unlike retransmission, even an exact duplicate inside a snapshot is bad.
pub(super) fn validate(room: &Timeline) -> Result<(), Fault> {
    validate_in(room, Scope::Exchange)
}

pub(super) fn validate_local(room: &Timeline) -> Result<(), Fault> {
    validate_in(room, Scope::LocalHistory)?;
    unshared(room.messages.iter())?;
    let mut batches = HashSet::new();
    for group in room.messages.chunk_by(|a, b| a.batch == b.batch) {
        if group[0].batch.is_some() && !batches.insert(batch_id(group)?) {
            return Err(Fault::Conflict);
        }
    }
    Ok(())
}

fn validate_in(room: &Timeline, scope: Scope) -> Result<(), Fault> {
    audience(room, scope)?;
    match room.status.as_str() {
        "open" | "closed" if scope == Scope::Exchange && room.messages.is_empty() => return Ok(()),
        "active" | "closed"
            if room
                .members
                .iter()
                .filter(|m| m.left_after.is_none())
                .count()
                >= 2 => {}
        _ => return Err(Fault::Invalid),
    }
    if scope == Scope::Exchange && room.messages.len() > MAX_MESSAGES {
        return Err(Fault::Limited);
    }
    let mut usage = Usage::default();
    let mut seen: HashMap<&str, (usize, &Message, bool)> =
        HashMap::with_capacity(room.messages.len());
    let mut changes: HashMap<&str, Vec<&Message>> = HashMap::new();
    for (position, msg) in room.messages.iter().enumerate() {
        let absent = |id: &str| {
            scope == Scope::LocalHistory
                && room
                    .members
                    .iter()
                    .any(|m| m.id == id && !m.stayed(position, position))
        };
        if absent(&msg.author) || msg.target.as_deref().is_some_and(absent) {
            return Err(Fault::Forbidden);
        }
        if let Some(parent) = msg.reply_to.as_deref() {
            let (_, _, answered) = seen.get_mut(parent).ok_or(Fault::Invalid)?;
            if *answered {
                return Err(Fault::Conflict);
            }
            *answered = true;
        }
        let prior = |id: &str| seen.get(id).map(|&(at, m, _)| (at, m));
        if edits::is_change(msg) && scope != Scope::Exchange {
            let earlier = changes.entry(msg.of.as_deref().unwrap_or_default());
            let earlier = earlier.or_default();
            if !edits::check(room, msg, false, position, prior, earlier.iter().copied())? {
                // Numbered histories must never contain a redundant delta.
                return Err(Fault::Conflict);
            }
            earlier.push(msg);
        } else {
            transition(room, msg, scope, position, prior)?;
            if !changes.is_empty()
                && let Some(at) = asked(msg, prior)
                && let first = &room.messages[edits::first(&room.messages, at)]
                && let Some(changes) = changes.get(first.id.as_str())
                && changes.iter().any(|change| change.kind == edits::DELETE)
            {
                return Err(Fault::Conflict);
            }
        }
        if seen.insert(&msg.id, (position, msg, false)).is_some() {
            return Err(Fault::Conflict);
        }
        if scope == Scope::Exchange {
            usage.record(msg)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::people::{Period, RoomBot};

    const HOST: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const GUEST: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const OTHER: &str = "cccccccccccccccccccccccccccccccc";

    fn room() -> Timeline {
        Timeline {
            id: "dddddddddddddddddddddddddddddddd".into(),
            title: "Trip".into(),
            direct: false,
            host: HOST.into(),
            status: "active".into(),
            members: [HOST, GUEST, OTHER]
                .into_iter()
                .map(|id| Member {
                    id: id.into(),
                    name: "Robin".into(),
                    joined_after: 0,
                    left_after: None,
                    earlier: Vec::new(),
                    bot: (id != OTHER).then(|| "봇".repeat(64)),
                    allow_bots: id == GUEST,
                    bots: Vec::new(),
                })
                .collect(),
            messages: Vec::new(),
            past: 0,
        }
    }

    fn message_id(n: usize) -> String {
        format!("{n:032x}")
    }

    fn post(n: usize, author: &str, kind: &str, parent: Option<usize>) -> Message {
        Message {
            id: message_id(n),
            author: author.into(),
            kind: kind.into(),
            target: None,
            reply_to: parent.map(message_id),
            text: match kind {
                "confirm" => CONFIRM,
                "cancel" => CANCEL,
                _ => "Hello",
            }
            .into(),
            via_bot: matches!(kind, "reply" | "offer" | "decision"),
            target_bot: None,
            author_bot: None,
            batch: None,
            quote: None,
            sent_at: None,
            files: None,
            of: None,
            emoji: None,
            on: None,
        }
    }

    fn renamed(n: usize, author: &str, from: &str, to: &str) -> Message {
        Message {
            text: serde_json::json!({"from":from, "to":to}).to_string(),
            ..post(n, author, NOTE, None)
        }
    }

    fn question(n: usize) -> Message {
        Message {
            target: Some(GUEST.into()),
            via_bot: true,
            ..post(n, HOST, "message", None)
        }
    }

    // A rejected live post must also fail when smuggled into a snapshot.
    fn reject(room: &mut Timeline, msg: Message) {
        let before = room.messages.len();
        assert!(append(room, msg.clone()).is_err());
        assert_eq!(room.messages.len(), before);
        room.messages.push(msg);
        assert!(validate(room).is_err());
        room.messages.pop();
    }

    #[test]
    fn room_needs_a_frozen_audience_to_receive_messages() {
        let mut room = room();
        room.status = "open".into();
        validate(&room).expect("Unicode bot names and nonunique display names are valid");
        reject(&mut room, question(1));
        room.members.truncate(1);
        room.status = "active".into();
        assert!(validate(&room).is_err());
        room.status = "closed".into();
        validate(&room).expect("can close before anyone joins");
        room.members.push(room.members[0].clone());
        assert!(validate(&room).is_err());
        room.members[1].id = OTHER.into();
        room.host = GUEST.into();
        assert!(validate(&room).is_err());
    }

    #[test]
    fn malformed_entries_cannot_be_imported_or_sent() {
        let mut room = room();
        reject(
            &mut room,
            post(1, "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee", "message", None),
        );
        reject(
            &mut room,
            Message {
                id: "ABC".into(),
                ..question(1)
            },
        );
        reject(
            &mut room,
            Message {
                text: "go\u{001b}back".into(),
                ..question(1)
            },
        );
        reject(
            &mut room,
            Message {
                text: "봇".repeat(MAX_TEXT / 3 + 1),
                ..question(1)
            },
        );
        reject(&mut room, post(1, HOST, "grant", None));
        room.members[2].allow_bots = true;
        assert!(validate(&room).is_err());
    }

    #[test]
    fn only_opted_in_bots_can_exchange_questions() {
        let mut room = room();
        reject(
            &mut room,
            Message {
                author: OTHER.into(),
                ..question(1)
            },
        );
        reject(
            &mut room,
            Message {
                target: None,
                ..question(1)
            },
        );
        reject(
            &mut room,
            Message {
                target: Some(OTHER.into()),
                ..question(1)
            },
        );
        reject(
            &mut room,
            Message {
                author: GUEST.into(),
                ..question(1)
            },
        );
        room.members[1].allow_bots = false;
        reject(&mut room, question(1));
        assert_eq!(
            can_address(&room, HOST, Some(GUEST), true, None, None, false),
            Err(Fault::Forbidden)
        );
        append(
            &mut room,
            Message {
                via_bot: false,
                ..question(1)
            },
        )
        .expect("human question");
        reject(&mut room, post(2, HOST, "reply", Some(1)));
        reject(
            &mut room,
            Message {
                via_bot: false,
                ..post(2, GUEST, "reply", Some(1))
            },
        );
        append(&mut room, post(2, GUEST, "reply", Some(1))).expect("addressed bot");
        reject(&mut room, post(3, GUEST, "offer", Some(1)));
        reject(&mut room, post(3, HOST, "reply", Some(2)));
        reject(
            &mut room,
            Message {
                reply_to: Some(message_id(2)),
                ..question(3)
            },
        );
    }

    #[test]
    fn consent_is_bound_to_one_requester_offer_and_owner() {
        let mut room = room();
        append(&mut room, question(1)).expect("delegated question");
        append(&mut room, post(2, GUEST, "offer", Some(1))).expect("offer");
        reject(&mut room, post(3, OTHER, "confirm", Some(2)));
        reject(&mut room, post(3, GUEST, "cancel", Some(2)));
        reject(&mut room, post(3, GUEST, "decision", Some(2)));
        reject(
            &mut room,
            Message {
                via_bot: true,
                ..post(3, HOST, "confirm", Some(2))
            },
        );
        reject(
            &mut room,
            Message {
                text: CANCEL.into(),
                ..post(3, HOST, "confirm", Some(2))
            },
        );
        let mut cancelled = room.clone();
        append(&mut cancelled, post(3, HOST, "cancel", Some(2))).expect("cancel");
        reject(&mut cancelled, post(4, HOST, "confirm", Some(2)));
        reject(&mut cancelled, post(4, GUEST, "decision", Some(3)));

        append(&mut room, post(3, HOST, "confirm", Some(2))).expect("requester's yes");
        reject(&mut room, post(4, HOST, "cancel", Some(2)));
        reject(&mut room, post(4, HOST, "decision", Some(3)));
        append(
            &mut room,
            Message {
                via_bot: false,
                ..post(4, GUEST, "decision", Some(3))
            },
        )
        .expect("owner answers directly");
        reject(&mut room, post(5, GUEST, "decision", Some(3)));
        validate(&room).expect("complete conversation");
        room.messages.swap(1, 2);
        assert!(validate(&room).is_err());
    }

    fn bot(id: i64) -> RoomBot {
        RoomBot {
            id,
            name: "Robin".into(),
            allow_bots: false,
        }
    }

    fn group() -> Timeline {
        let mut room = room();
        for member in &mut room.members[..2] {
            member.bot = None;
            member.allow_bots = false;
            member.bots = vec![bot(3), bot(7)];
        }
        room
    }

    fn ask(n: usize, target: &str, bot: i64) -> Message {
        Message {
            target: Some(target.into()),
            target_bot: Some(bot),
            ..post(n, HOST, "message", None)
        }
    }

    fn answer(n: usize, kind: &str, parent: usize, bot: i64) -> Message {
        Message {
            author_bot: Some(bot),
            ..post(n, GUEST, kind, Some(parent))
        }
    }

    fn reject_local(room: &mut Timeline, msg: Message) {
        let before = room.messages.len();
        assert!(append_local(room, msg.clone()).is_err());
        assert_eq!(room.messages.len(), before);
        room.messages.push(msg);
        assert!(validate_local(room).is_err());
        room.messages.pop();
    }

    #[test]
    fn local_roster_counts_people_and_bots_separately() {
        let mut room = group();
        for n in room.members.len()..MAX_MEMBERS {
            room.members.push(Member {
                id: message_id(n),
                ..room.members[2].clone()
            });
        }
        room.members[2].bots = vec![bot(1), bot(2), bot(3), bot(4)];
        validate_local(&room).expect("eight people and eight bots, IDs scoped to owners");
        room.members[3].bot = Some("Extra".into());
        assert!(validate_local(&room).is_err());
        room.members[3].bot = None;
        room.members[2].allow_bots = true;
        assert!(validate_local(&room).is_err());
        room.members[2].allow_bots = false;
        room.members[2].bot = Some("Ambiguous".into());
        assert!(validate_local(&room).is_err());
        room.members[2].bot = None;
        for ids in [vec![1], vec![0, 1], vec![7, 7], vec![7, 3]] {
            room.members[2].bots = ids.into_iter().map(bot).collect();
            assert!(validate_local(&room).is_err());
        }
        room.members[2].bots = vec![bot(1), bot(2)];
        room.members[2].bots[1].name = "봇".repeat(65);
        assert!(validate_local(&room).is_err());
    }

    #[test]
    fn only_local_people_can_ask_their_own_bot() {
        let mut legacy = room();
        let own = Message {
            target: Some(HOST.into()),
            ..post(1, HOST, "message", None)
        };
        reject(&mut legacy, own.clone());
        reject_local(&mut legacy, ask(1, HOST, 3));
        append_local(&mut legacy, own).expect("my only room bot");
        append_local(&mut legacy, post(2, HOST, "reply", Some(1))).expect("own reply");
        validate_local(&legacy).expect("single-bot local history");
        assert!(validate(&legacy).is_err());

        let mut room = group();
        reject_local(
            &mut room,
            Message {
                target: Some(HOST.into()),
                ..post(1, HOST, "message", None)
            },
        );
        reject_local(
            &mut room,
            Message {
                target_bot: Some(3),
                ..post(1, HOST, "message", None)
            },
        );
        reject_local(
            &mut room,
            Message {
                author_bot: Some(3),
                ..ask(1, HOST, 7)
            },
        );
        reject_local(
            &mut room,
            Message {
                via_bot: true,
                author_bot: Some(3),
                ..ask(1, HOST, 7)
            },
        );
        can_address(&room, HOST, Some(HOST), false, None, Some(3), true)
            .expect("explicit own target");
        append_local(&mut room, ask(1, HOST, 3)).expect("my selected bot");
        reject_local(&mut room, answer(2, "reply", 1, 3));
        append_local(
            &mut room,
            Message {
                author: HOST.into(),
                ..answer(2, "reply", 1, 3)
            },
        )
        .expect("right owner and bot");
        validate_local(&room).expect("own bot answered publicly");
    }

    #[test]
    fn local_delegation_checks_both_bot_identities_without_viewer_flags() {
        let mut room = group();
        let delegated = Message {
            via_bot: true,
            author_bot: Some(3),
            ..ask(1, GUEST, 7)
        };
        for id in [None, Some(9)] {
            reject_local(
                &mut room,
                Message {
                    author_bot: id,
                    ..delegated.clone()
                },
            );
            reject_local(
                &mut room,
                Message {
                    target_bot: id,
                    ..delegated.clone()
                },
            );
        }
        room.members[1].bots[0].allow_bots = true;
        can_address(&room, HOST, Some(GUEST), true, Some(3), Some(7), true)
            .expect("a stale viewer flag on a sibling does not limit addressing");
        append_local(&mut room, delegated).expect("delegated question");
        room.members[1].bots[0].allow_bots = false;
        validate_local(&room).expect("canonical local history");
        append_local(&mut room, ask(2, GUEST, 3)).expect("a human can ask directly");
    }

    #[test]
    fn consent_and_decisions_stay_bound_to_the_addressed_bot() {
        let mut room = group();
        append_local(
            &mut room,
            Message {
                via_bot: true,
                author_bot: Some(3),
                ..ask(1, GUEST, 7)
            },
        )
        .expect("delegation");
        for kind in ["reply", "offer"] {
            reject_local(&mut room, post(2, GUEST, kind, Some(1)));
            reject_local(&mut room, answer(2, kind, 1, 3));
            reject_local(
                &mut room,
                Message {
                    target_bot: Some(7),
                    ..answer(2, kind, 1, 7)
                },
            );
        }
        append_local(&mut room, answer(2, "offer", 1, 7)).expect("addressed bot's offer");
        for kind in ["confirm", "cancel"] {
            reject_local(
                &mut room,
                Message {
                    author_bot: Some(3),
                    ..post(3, HOST, kind, Some(2))
                },
            );
            reject_local(&mut room, post(3, OTHER, kind, Some(2)));
        }
        append_local(&mut room, post(3, HOST, "confirm", Some(2))).expect("requesting person");
        reject_local(&mut room, post(4, GUEST, "decision", Some(3)));
        reject_local(&mut room, answer(4, "decision", 3, 3));
        reject_local(
            &mut room,
            Message {
                via_bot: false,
                ..answer(4, "decision", 3, 7)
            },
        );
        let mut direct = room.clone();
        append_local(
            &mut direct,
            Message {
                via_bot: false,
                ..post(4, GUEST, "decision", Some(3))
            },
        )
        .expect("owner's own words");
        validate_local(&direct).expect("direct decision");
        append_local(&mut room, answer(4, "decision", 3, 7)).expect("reviewed bot answer");
        validate_local(&room).expect("bot decision");
    }

    fn batch() -> Vec<Message> {
        vec![
            ask(1, GUEST, 3),
            ask(2, GUEST, 7),
            ask(3, HOST, 3),
            ask(4, HOST, 7),
        ]
        .into_iter()
        .map(|msg| Message {
            batch: Some(message_id(99)),
            ..msg
        })
        .collect()
    }

    #[test]
    fn a_batch_is_one_visible_post_with_independent_replies() {
        let mut room = group();
        let mut messages = batch();
        reject_local(&mut room, messages[0].clone());
        assert!(append_batch_local(&mut room, messages[..1].to_vec()).is_err());
        for replacement in [
            Message {
                id: message_id(1),
                ..messages[3].clone()
            },
            Message {
                target_bot: Some(3),
                ..messages[3].clone()
            },
            Message {
                target_bot: Some(9),
                ..messages[3].clone()
            },
            Message {
                text: "Hidden".into(),
                ..messages[3].clone()
            },
            Message {
                author: OTHER.into(),
                ..messages[3].clone()
            },
            Message {
                batch: Some(message_id(98)),
                ..messages[3].clone()
            },
            Message {
                target: None,
                target_bot: None,
                ..messages[3].clone()
            },
        ] {
            let mut invalid = messages.clone();
            invalid[3] = replacement;
            assert!(append_batch_local(&mut room, invalid.clone()).is_err());
            assert!(room.messages.is_empty());
            room.messages = invalid;
            assert!(validate_local(&room).is_err());
            room.messages.clear();
        }
        let tail = messages.split_off(2);
        append_batch_local(&mut room, messages).expect("two targets");
        append_local(&mut room, answer(5, "reply", 2, 7)).expect("second bot answers first");
        reject_local(&mut room, answer(6, "offer", 1, 7));
        append_local(&mut room, answer(6, "offer", 1, 3)).expect("first bot offers");
        validate_local(&room).expect("independent chains");
        assert!(append_batch_local(&mut room, tail.clone()).is_err());
        room.messages.extend(tail);
        assert!(validate_local(&room).is_err(), "a batch cannot be reopened");
    }

    #[test]
    fn local_history_outlives_the_invitation_exchange_budget() {
        let mut room = group();
        room.messages = (8..MAX_MESSAGES + 8)
            .map(|n| post(n, OTHER, "message", None))
            .collect();
        append_batch_local(&mut room, batch()).expect("a full batch beyond the old limit");
        append_local(&mut room, answer(5, "reply", 1, 3)).expect("a late answer");
        validate_local(&room).expect("long group history");
    }

    #[test]
    fn a_departure_keeps_attribution_but_ends_access_and_open_chains() {
        let mut room = room();
        room.members[1].allow_bots = false;
        can_address(&room, HOST, Some(GUEST), true, None, None, true)
            .expect("single-bot local delegation");
        append_local(&mut room, question(1)).expect("before leaving");
        room.members[1].left_after = Some(1);
        validate_local(&room).expect("former target in history");
        assert!(validate(&room).is_err());
        reject_local(&mut room, post(2, GUEST, "reply", Some(1)));
        reject_local(&mut room, post(3, GUEST, "message", None));
        reject_local(&mut room, question(4));
        append_local(&mut room, post(5, OTHER, "message", None)).expect("remaining members");
        validate_local(&room).expect("group still active");
    }

    #[test]
    fn pre_join_history_is_bounded_and_local_only() {
        let mut room = room();
        room.messages.push(question(1));
        room.members[2].joined_after = 1;
        validate_local(&room).expect("new member can read the existing question");
        assert!(validate(&room).is_err());
        room.members[2].joined_after = 2;
        assert!(validate_local(&room).is_err());
        let mut member = serde_json::to_value(&room.members[2]).expect("member");
        member["joined_after"] = serde_json::json!(0);
        assert!(serde_json::from_value::<Member>(member).is_err());
    }

    /// GUEST left after two posts with bot 5 and is back since the third.
    fn returned() -> Timeline {
        let mut room = room();
        room.members[1].allow_bots = false;
        room.members[1].joined_after = 3;
        room.members[1].earlier = vec![Period {
            joined_after: 0,
            left_after: 2,
            bots: vec![bot(5)],
        }];
        room.messages = vec![
            ask(1, GUEST, 5),
            post(2, GUEST, "message", None),
            post(3, OTHER, "message", None),
        ];
        room
    }

    #[test]
    fn each_membership_has_its_own_bots_and_what_was_open_ends_with_it() {
        let mut room = returned();
        validate_local(&room).expect("history of both");
        assert!(validate(&room).is_err());
        reject_local(&mut room, answer(4, "reply", 1, 5));
        reject_local(&mut room, post(4, GUEST, "reply", Some(1)));
        reject_local(&mut room, ask(4, GUEST, 5));
        let now = Message {
            target: Some(GUEST.into()),
            ..post(4, HOST, "message", None)
        };
        append_local(&mut room, now).expect("the bot of now");
        append_local(&mut room, post(5, GUEST, "reply", Some(4))).expect("its answer");
        validate_local(&room).expect("history");
        for change in [
            |room: &mut Timeline| room.messages[0].target_bot = None,
            |room: &mut Timeline| room.messages[2].author = GUEST.into(),
            |room: &mut Timeline| room.members[1].joined_after = 1,
            |room: &mut Timeline| room.members[1].earlier[0].left_after = 1,
            |room: &mut Timeline| room.members[1].earlier[0].bots[0].id = 6,
            |room: &mut Timeline| {
                let period = room.members[1].earlier[0].clone();
                room.members[1].earlier.push(period);
            },
        ] {
            let mut wrong = room.clone();
            change(&mut wrong);
            assert!(validate_local(&wrong).is_err());
        }
        let old = serde_json::to_value(&room.members[0]).expect("member");
        assert!(
            old.get("earlier").is_none(),
            "an old server knows no such field"
        );
    }

    #[test]
    fn whoever_left_takes_no_place_but_an_old_server_counts_them() {
        let mut room = returned();
        assert!(needed(&room.members).eq([REJOIN]));
        room.members[1].earlier.clear();
        let other = room.members[2].clone();
        let person = |n: usize| Member {
            id: message_id(n),
            ..other.clone()
        };
        let mut members: Vec<Member> = (0..MAX_MEMBERS).map(person).collect();
        let more = person(MAX_MEMBERS);
        assert_eq!(needed(&members[..OLD_MEMBERS]).next(), None);
        assert!(needed(&members[..=OLD_MEMBERS]).eq([LARGE]));
        room.host.clone_from(&members[0].id);
        room.messages.clear();
        std::mem::swap(&mut room.members, &mut members);
        validate_local(&room).expect("as many as there can be");
        room.members.push(more);
        assert!(validate_local(&room).is_err());
        room.members[3].left_after = Some(0);
        validate_local(&room).expect("one of them left");
        let mut former = room.members[3].clone();
        for n in room.members.len()..MAX_PERIODS {
            former.id = message_id(n);
            room.members.push(former.clone());
        }
        validate_local(&room).expect("as many as there ever can be");
        former.id = message_id(MAX_PERIODS);
        room.members.push(former);
        assert!(validate_local(&room).is_err());
        let mut exchange = super::tests::room();
        let other = exchange.members[2].clone();
        exchange.members.extend((3..=OLD_MEMBERS).map(|n| Member {
            id: message_id(n),
            ..other.clone()
        }));
        assert!(
            validate(&exchange).is_err(),
            "no large room of an invitation code"
        );
    }

    #[test]
    fn network_snapshots_and_posts_never_accept_local_extensions() {
        let mut incoming = group();
        incoming.status = "open".into();
        assert!(
            validate(&incoming).is_err(),
            "no multi-bot redemption or pull"
        );
        let mut room = room();
        reject(
            &mut room,
            Message {
                author_bot: Some(3),
                ..question(1)
            },
        );
        reject(
            &mut room,
            Message {
                target_bot: Some(7),
                ..question(1)
            },
        );
        reject(
            &mut room,
            Message {
                batch: Some(message_id(99)),
                via_bot: false,
                ..question(1)
            },
        );
        append(&mut room, question(1)).expect("legacy exchange");
        reject(&mut room, answer(2, "reply", 1, 3));
        reject(&mut room, answer(2, "offer", 1, 7));
        let mut member = serde_json::to_value(&room.members[0]).expect("public member");
        member["bots"] = serde_json::json!([]);
        assert!(serde_json::from_value::<Member>(member).is_err());
        for field in ["target_bot", "author_bot", "batch"] {
            let mut msg = serde_json::to_value(question(2)).expect("public question");
            msg[field] = serde_json::Value::Null;
            assert!(serde_json::from_value::<Message>(msg).is_err());
        }
    }

    #[test]
    fn additions_enter_a_room_only_when_every_server_takes_them() {
        let mut plain = [post(1, OTHER, "message", None)];
        equip(&mut plain, false, false, Some(&message_id(9)), Some(5)).expect("today's format");
        assert!(plain[0].quote.is_none() && plain[0].sent_at.is_none());
        let quoting = Message {
            quote: Some(message_id(9)),
            ..plain[0].clone()
        };
        let timed = Message {
            sent_at: Some(5),
            ..plain[0].clone()
        };
        for addition in [quoting, timed, renamed(1, OTHER, "Trip", "Camping")] {
            assert_eq!(
                equip(&mut [addition.clone()], false, false, None, None),
                Err(Fault::Forbidden)
            );
            let mut accepted = [addition.clone()];
            equip(&mut accepted, true, false, None, Some(7)).expect("a capable room");
            // Whatever an author claims, only the ordering engine dates it.
            assert_eq!(accepted[0].sent_at, Some(7));
            assert_eq!(accepted[0].quote, addition.quote);
            // Rooms of invitation codes never get any.
            reject(&mut room(), addition);
        }
        let mut pictured = [with_files(post(1, OTHER, "message", None), &[file(1)])];
        for (capable, files) in [(false, true), (true, false)] {
            assert_eq!(
                equip(&mut pictured, capable, files, None, None),
                Err(Fault::Forbidden)
            );
        }
        equip(&mut pictured, true, true, None, None).expect("every server takes files");
        reject(&mut room(), pictured[0].clone());
        let old = serde_json::to_value(&plain[0]).expect("message");
        for field in ["quote", "sent_at", "files"] {
            assert!(old.get(field).is_none(), "an old server knows no {field}");
        }
    }

    fn file(n: usize) -> serde_json::Value {
        serde_json::json!({"id":message_id(100 + n), "name":format!("{n}.csv"), "type":"csv",
            "size":12, "sha256":"ab".repeat(32)})
    }

    fn picture(n: usize) -> serde_json::Value {
        serde_json::json!({"id":message_id(200 + n), "type":"image/png", "size":70,
            "sha256":"ab".repeat(32), "image":true})
    }

    fn with_files(msg: Message, files: &[serde_json::Value]) -> Message {
        Message {
            files: Some(serde_json::from_value(files.into()).expect("files")),
            ..msg
        }
    }

    #[test]
    fn only_a_persons_message_brings_files_and_each_once() {
        let mut room = room();
        let wordless = |n| Message {
            text: String::new(),
            ..post(n, OTHER, "message", None)
        };
        append_local(
            &mut room,
            with_files(wordless(1), &[picture(1), file(1), file(2)]),
        )
        .expect("a post of files alone");
        validate_local(&room).expect("history with files");

        let changed = |field: &str, value: serde_json::Value| {
            let mut file = file(3);
            file[field] = value;
            file
        };
        let seven: Vec<_> = (10..17).map(file).collect();
        let large = serde_json::json!(4 * 1024 * 1024);
        let pictures: Vec<_> = (1..4)
            .map(|n| {
                let mut picture = picture(10 + n);
                picture["size"] = large.clone();
                picture
            })
            .collect();
        for files in [
            vec![],
            seven,
            // Eight mebibytes of pictures are the most.
            pictures,
            // Taken by the post before, and twice in one.
            vec![file(1)],
            vec![file(3), file(3)],
            vec![changed("id", "short".into())],
            vec![changed("name", "".into())],
            vec![changed("name", "a/b".into())],
            vec![changed("name", "Bearer fake123456789012".into())],
            vec![changed("type", "image/svg+xml".into())],
            vec![changed("type", "image/png".into())],
            vec![changed("image", true.into())],
            vec![changed("size", 0.into())],
            vec![changed("size", (1024 * 1024 + 1).into())],
            vec![changed("text", 5.into())],
            vec![changed("truncated", true.into())],
            vec![changed("sha256", "AB".repeat(32).into())],
        ] {
            reject_local(&mut room, with_files(wordless(2), &files));
        }
        reject_local(&mut room, wordless(2));
        reject_local(&mut room, with_files(question(2), &[file(3)]));
        append_local(&mut room, question(3)).expect("a question");
        let reply = post(4, GUEST, "reply", Some(3));
        reject_local(&mut room, with_files(reply, &[file(3)]));

        // One message to several bots has its files once.
        let mut room = group();
        let mut wordless = batch();
        for message in &mut wordless {
            message.text.clear();
        }
        assert!(append_batch_local(&mut room, wordless.clone()).is_err());
        let last = wordless.len() - 1;
        let mut late = wordless.clone();
        late[last] = with_files(late[last].clone(), &[file(3)]);
        assert!(append_batch_local(&mut room, late).is_err());
        wordless[0] = with_files(wordless[0].clone(), &[file(3)]);
        append_batch_local(&mut room, wordless).expect("files for several bots");
        validate_local(&room).expect("history with a batch of files");
        for question in &room.messages {
            assert_eq!(files::of_question(&room.messages, question).len(), 1);
        }
    }

    #[test]
    fn a_person_quotes_only_an_earlier_post_of_the_room() {
        let mut room = room();
        let quoting = |msg: Message, quoted: usize| Message {
            quote: Some(message_id(quoted)),
            ..msg
        };
        append_local(&mut room, post(1, OTHER, "message", None)).expect("a post");
        append_local(&mut room, renamed(2, OTHER, "Trip", "Camping")).expect("a note");
        for quoted in [2, 3, 4] {
            reject_local(&mut room, quoting(post(3, HOST, "message", None), quoted));
        }
        reject_local(&mut room, quoting(question(3), 1));
        let answer = Message {
            sent_at: Some(5),
            ..quoting(post(3, HOST, "message", None), 1)
        };
        reject_local(
            &mut room,
            Message {
                sent_at: Some(-1),
                ..answer.clone()
            },
        );
        append_local(&mut room, answer.clone()).expect("a dated reply");
        // Sent again after a lost receipt, without the time it got.
        append_local(
            &mut room,
            Message {
                sent_at: None,
                ..answer
            },
        )
        .expect("the same post");
        validate_local(&room).expect("history");
        assert_eq!(room.messages.len(), 3);

        let mut room = group();
        room.messages.push(post(8, OTHER, "message", None));
        let mut both = batch();
        for msg in &mut both {
            msg.quote = Some(message_id(8));
        }
        let mut uneven = both.clone();
        uneven[1].quote = None;
        assert!(append_batch_local(&mut room, uneven).is_err());
        append_batch_local(&mut room, both).expect("one reply to several bots");
        validate_local(&room).expect("history");
    }

    fn change(n: usize, author: &str, kind: &str, of: usize) -> Message {
        Message {
            of: Some(message_id(of)),
            text: if kind == "edit" { "Later" } else { "" }.into(),
            ..post(n, author, kind, None)
        }
    }

    fn reaction(n: usize, author: &str, of: usize, on: bool) -> Message {
        Message {
            emoji: Some("🎉".into()),
            on: Some(on),
            ..change(n, author, "react", of)
        }
    }

    #[test]
    fn only_its_author_changes_a_post_and_only_until_it_is_deleted() {
        let mut room = group();
        append_local(&mut room, post(1, OTHER, "message", None)).expect("a post");
        append_local(&mut room, ask(2, GUEST, 3)).expect("a question");
        append_local(&mut room, answer(3, "reply", 2, 3)).expect("an answer");
        for refused in [
            change(4, HOST, "edit", 1),
            change(4, HOST, "delete", 1),
            // A bot's words are not its owner's to rewrite.
            change(4, GUEST, "edit", 3),
            change(4, OTHER, "edit", 9),
            change(4, OTHER, "edit", 4),
            Message {
                emoji: Some("not emoji".into()),
                ..reaction(4, HOST, 1, true)
            },
            Message {
                text: String::new(),
                ..change(4, OTHER, "edit", 1)
            },
            Message {
                text: "why".into(),
                ..change(4, OTHER, "delete", 1)
            },
            Message {
                via_bot: true,
                ..change(4, OTHER, "delete", 1)
            },
            Message {
                on: Some(true),
                ..change(4, OTHER, "delete", 1)
            },
            Message {
                quote: Some(message_id(1)),
                ..change(4, OTHER, "edit", 1)
            },
            Message {
                of: Some(message_id(1)),
                ..post(4, OTHER, "message", None)
            },
        ] {
            reject_local(&mut room, refused);
        }
        append_local(&mut room, reaction(4, HOST, 1, true)).expect("a reaction");
        append_local(&mut room, reaction(5, HOST, 1, true)).expect("idempotent add");
        assert_eq!(room.messages.last().expect("one delta").id, message_id(4));
        let mut duplicate = room.clone();
        duplicate.messages.push(reaction(5, HOST, 1, true));
        assert_eq!(validate_local(&duplicate), Err(Fault::Conflict));
        append_local(&mut room, change(5, OTHER, "edit", 1)).expect("an edit");
        reject_local(&mut room, change(6, OTHER, "edit", 5));
        append_local(&mut room, change(6, GUEST, "delete", 3)).expect("their bot's answer");
        append_local(&mut room, change(7, OTHER, "delete", 1)).expect("their own");
        for refused in [
            change(8, OTHER, "delete", 1),
            change(8, OTHER, "edit", 1),
            reaction(8, HOST, 1, false),
        ] {
            reject_local(&mut room, refused);
        }
        validate_local(&room).expect("history");
    }

    #[test]
    fn room_reaction_bots_are_explicit_separate_actors_and_cannot_impersonate_people() {
        let mut room = room();
        append_local(&mut room, post(1, OTHER, "message", None)).expect("post");
        let human = reaction(2, HOST, 1, true);
        append_local(&mut room, human.clone()).expect("owner reacts");
        let bot = Message {
            id: message_id(3),
            author_bot: Some(7),
            via_bot: true,
            ..human.clone()
        };
        append_local(&mut room, bot.clone()).expect("singleton bot reacts separately");
        validate_local(&room).expect("received history keeps exact bot identity");
        let seats = [(HOST.into(), vec![7])];
        edits::check_seats(&room, &room.messages, &seats, 0).expect("exact singleton");
        assert_eq!(
            edits::check_seats(&room, &room.messages, &[(HOST.into(), vec![8])], 0),
            Err(Fault::Forbidden)
        );
        for refused in [
            Message {
                author_bot: None,
                ..bot.clone()
            },
            Message {
                via_bot: false,
                ..bot.clone()
            },
            Message {
                author: OTHER.into(),
                ..bot.clone()
            },
            Message {
                kind: "delete".into(),
                emoji: None,
                on: None,
                ..bot.clone()
            },
        ] {
            let mut copy = room.clone();
            copy.messages.pop();
            reject_local(&mut copy, refused);
        }
        // In a private friend's exchange only the addressed bot participates:
        // its owner's person and another bot of theirs cannot react.
        room.direct = true;
        room.members.retain(|member| member.id != GUEST);
        room.messages.remove(1);
        room.messages[0].target = Some(HOST.into());
        validate_local(&room).expect("addressed singleton bot in private exchange");
        let mut human = room.clone();
        human.messages.pop();
        reject_local(&mut human, reaction(4, HOST, 1, true));
        let mut other_bot = room.clone();
        other_bot.members[0].bot = None;
        other_bot.members[0].bots = vec![
            RoomBot {
                id: 7,
                name: "Guide".into(),
                allow_bots: false,
            },
            RoomBot {
                id: 8,
                name: "Maps".into(),
                allow_bots: false,
            },
        ];
        other_bot.messages[0].target_bot = Some(8);
        assert_eq!(validate_local(&other_bot), Err(Fault::Forbidden));
        other_bot.messages.pop();
        assert_eq!(append_local(&mut other_bot, bot), Err(Fault::Forbidden));
    }

    #[test]
    fn paged_room_reactions_use_local_indices_for_the_canonical_post() {
        let mut room = room();
        room.past = 100;
        append_local(&mut room, post(1, OTHER, "message", None)).expect("recent post");
        append_local(&mut room, reaction(2, HOST, 1, true)).expect("react beyond archived prefix");
        assert_eq!(room.count(), 102);
    }

    #[test]
    fn nobody_answers_a_deleted_question() {
        let mut room = group();
        append_batch_local(&mut room, batch()).expect("one question to several bots");
        let (first, second) = (room.messages[0].clone(), room.messages[1].clone());
        let to = |msg: &Message| (msg.target.clone(), msg.target_bot);
        let delete = |of: &Message| Message {
            of: Some(of.id.clone()),
            ..change(20, HOST, "delete", 1)
        };
        // The first entry stands for the message.
        reject_local(&mut room, delete(&second));
        append_local(&mut room, delete(&first)).expect("deleted");
        for question in [&first, &second] {
            let (Some(owner), bot) = to(question) else {
                panic!("a question")
            };
            let reply = Message {
                author_bot: bot,
                reply_to: Some(question.id.clone()),
                ..post(21, &owner, "reply", None)
            };
            reject_local(&mut room, reply);
        }
    }

    #[test]
    fn a_note_names_the_old_and_new_title_and_nobody_answers_it() {
        let mut room = room();
        let note = renamed(1, GUEST, "Trip", "Camping");
        for text in [
            "Camping".to_owned(),
            r#"{"from":"Trip","to":"Camping","by":"me"}"#.to_owned(),
            renamed(1, GUEST, "Trip", "Trip").text,
            renamed(1, GUEST, "Trip", " ").text,
            renamed(1, GUEST, "Trip", "a\nb").text,
            renamed(1, GUEST, "Trip", &"a".repeat(121)).text,
        ] {
            reject_local(
                &mut room,
                Message {
                    text,
                    ..note.clone()
                },
            );
        }
        reject_local(
            &mut room,
            Message {
                via_bot: true,
                ..note.clone()
            },
        );
        reject_local(
            &mut room,
            Message {
                target: Some(HOST.into()),
                ..note.clone()
            },
        );
        assert_eq!(
            append_local(&mut room, renamed(1, GUEST, "Plans", "Camping")),
            Err(Fault::Conflict)
        );
        append_local(&mut room, note).expect("renamed");
        assert_eq!(room.title, "Camping");
        reject_local(&mut room, post(2, HOST, "reply", Some(1)));
        room.members[1].left_after = Some(1);
        validate_local(&room).expect("history of someone who left");
        assert!(append_local(&mut room, renamed(2, GUEST, "Camping", "Mine")).is_err());

        // The owner of an asked bot does not see that chat.
        room.members.truncate(2);
        room.members[1].left_after = None;
        room.members[1].allow_bots = false;
        room.members[0].bot = None;
        room.direct = true;
        room.messages.clear();
        room.title = "Trip".into();
        reject_local(&mut room, renamed(1, GUEST, "Trip", "Lakes"));
        append_local(&mut room, renamed(1, HOST, "Trip", "Lakes")).expect("the asker");
    }

    #[test]
    fn retries_never_rewrite_the_log_or_reopen_the_room() {
        let mut room = room();
        let msg = post(1, OTHER, "message", None);
        append(&mut room, msg.clone()).expect("plain message");
        reject(&mut room, post(2, GUEST, "reply", Some(1)));
        reject(
            &mut room,
            Message {
                author: HOST.into(),
                ..msg.clone()
            },
        );
        room.status = "closed".into();
        append(&mut room, msg.clone()).expect("lost acknowledgment");
        assert_eq!(room.messages.len(), 1);
        assert_eq!(append(&mut room, question(2)), Err(Fault::Conflict));
        validate(&room).expect("closed history");
        room.messages.push(msg);
        assert!(validate(&room).is_err());
    }

    #[test]
    fn pending_consent_cannot_be_crowded_out() {
        let mut room = room();
        for n in 4..MAX_MESSAGES {
            append(&mut room, post(n, OTHER, "message", None)).expect("space for people");
        }
        append(&mut room, question(0)).expect("last question");
        reject(&mut room, post(MAX_MESSAGES, OTHER, "message", None));
        append(&mut room, post(1, GUEST, "offer", Some(0))).expect("reserved offer");
        append(&mut room, post(2, HOST, "confirm", Some(1))).expect("reserved confirmation");
        reject(&mut room, post(MAX_MESSAGES, OTHER, "message", None));
        append(&mut room, post(3, GUEST, "decision", Some(2))).expect("reserved answer");
        validate(&room).expect("full history");
    }

    #[test]
    fn maximum_escaped_text_still_fits_the_exchange() {
        let mut room = room();
        let full = |msg: Message| Message {
            text: "\\".repeat(MAX_TEXT),
            ..msg
        };
        for n in 4..MAX_TOTAL_TEXT / MAX_TEXT {
            append(&mut room, full(post(n, OTHER, "message", None))).expect("space for text");
        }
        append(&mut room, full(question(0))).expect("full question");
        reject(&mut room, post(MAX_MESSAGES, OTHER, "message", None));
        append(&mut room, full(post(1, GUEST, "offer", Some(0)))).expect("full offer");
        append(&mut room, post(2, HOST, "confirm", Some(1))).expect("confirmation");
        append(&mut room, full(post(3, GUEST, "decision", Some(2)))).expect("full answer");
        validate(&room).expect("complete snapshot");
        let encoded = serde_json::to_vec(&room).expect("room JSON");
        assert!(encoded.len() < crate::outbound::MAX_BODY_BYTES);
    }
}
