//! The host authenticates the author before appending. A guest replays the
//! same transitions on the host's snapshot before accepting it as an extension
//! of its own copy. None of these public messages grants local owner authority.

use std::collections::HashMap;

use super::{CANCEL, CONFIRM, Member, Message, Timeline, check_text};
use crate::Fault;

pub(super) const MAX_MEMBERS: usize = 8;
pub(super) const MAX_MESSAGES: usize = 256;
const MAX_TEXT: usize = 4096;
// check_text excludes controls other than tab, CR and LF. JSON can therefore
// at most double the text, leaving 128 KiB for the roster, IDs and framing.
const MAX_TOTAL_TEXT: usize = 448 * 1024;

pub(super) fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub(crate) fn label(text: &str, max: usize) -> Result<(), Fault> {
    check_text(text, max)?;
    if text.chars().any(char::is_control) {
        return Err(Fault::Invalid);
    }
    Ok(())
}

fn audience(room: &Timeline) -> Result<(), Fault> {
    if !valid_id(&room.id)
        || !(1..=MAX_MEMBERS).contains(&room.members.len())
        || room.members[0].id != room.host
    {
        return Err(Fault::Invalid);
    }
    label(&room.title, 120)?;
    for (index, member) in room.members.iter().enumerate() {
        if !valid_id(&member.id)
            || room.members[..index].iter().any(|m| m.id == member.id)
            || (member.allow_bots && member.bot.is_none())
        {
            return Err(Fault::Invalid);
        }
        label(&member.name, 80)?;
        if let Some(bot) = &member.bot {
            // Local bot names are limited in Unicode scalar values, not bytes.
            label(bot, 64 * 4)?;
            if bot.chars().count() > 64 {
                return Err(Fault::Invalid);
            }
        }
    }
    Ok(())
}

fn sender(
    members: &[Member],
    author: &str,
    target: Option<&str>,
    via_bot: bool,
) -> Result<(), Fault> {
    let from = members
        .iter()
        .find(|m| m.id == author)
        .ok_or(Fault::Forbidden)?;
    let Some(target) = target else {
        return if via_bot { Err(Fault::Invalid) } else { Ok(()) };
    };
    let to = members
        .iter()
        .find(|m| m.id == target)
        .ok_or(Fault::Invalid)?;
    if author == target || to.bot.is_none() || (via_bot && (from.bot.is_none() || !to.allow_bots)) {
        return Err(Fault::Forbidden);
    }
    Ok(())
}

/// A question reserves the longest possible continuation: offer, confirm,
/// decision. Each step consumes one reservation, releasing any unused bytes.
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

fn capacity(room: &Timeline, addressed: bool, bytes: usize) -> Result<(), Fault> {
    let mut usage = Usage::default();
    for msg in &room.messages {
        usage.record(msg)?;
    }
    usage.start(addressed, bytes)
}

/// Before spending a model call on a delegated question. The final append
/// checks the actual text and the then-current timeline again.
pub(super) fn can_send(
    room: &Timeline,
    author: &str,
    target: Option<&str>,
    via_bot: bool,
) -> Result<(), Fault> {
    if room.status != "active" {
        return Err(Fault::Conflict);
    }
    sender(&room.members, author, target, via_bot)?;
    capacity(room, target.is_some(), if via_bot { MAX_TEXT } else { 1 })
}

/// Only an original message can address a bot. For subsequent steps the
/// exact parent determines both the next allowed kind and who can send it.
fn transition<'a>(
    members: &[Member],
    msg: &Message,
    prior: impl Fn(&str) -> Option<&'a Message>,
) -> Result<(), Fault> {
    if !valid_id(&msg.id) {
        return Err(Fault::Invalid);
    }
    check_text(&msg.text, MAX_TEXT)?;
    let Some(parent_id) = &msg.reply_to else {
        if msg.kind != "message" {
            return Err(Fault::Invalid);
        }
        return sender(members, &msg.author, msg.target.as_deref(), msg.via_bot);
    };
    if msg.target.is_some() {
        return Err(Fault::Invalid);
    }
    let parent = prior(parent_id).ok_or(Fault::Invalid)?;
    let previous_author = || {
        parent
            .reply_to
            .as_deref()
            .and_then(prior)
            .map(|m| &m.author)
    };
    let allowed = match (parent.kind.as_str(), msg.kind.as_str()) {
        ("message", "offer" | "reply") => {
            msg.via_bot && parent.target.as_ref() == Some(&msg.author)
        }
        ("offer", "confirm" | "cancel") => {
            !msg.via_bot
                && previous_author() == Some(&msg.author)
                && msg.text
                    == if msg.kind == "confirm" {
                        CONFIRM
                    } else {
                        CANCEL
                    }
        }
        ("confirm", "decision") => previous_author() == Some(&msg.author),
        _ => return Err(Fault::Invalid),
    };
    if !allowed {
        return Err(Fault::Forbidden);
    }
    Ok(())
}

/// Append to a known valid timeline. An identical retransmission acknowledges
/// the original post even after closure; it never adds another copy.
pub(super) fn append(room: &mut Timeline, msg: Message) -> Result<(), Fault> {
    let prior = |id: &str| room.messages.iter().find(|m| m.id == id);
    if let Some(first) = prior(&msg.id) {
        return if first == &msg {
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
    transition(&room.members, &msg, prior)?;
    if msg.kind == "message" {
        capacity(room, msg.target.is_some(), msg.text.len())?;
    }
    room.messages.push(msg);
    Ok(())
}

/// A closed room can retain its active history or have closed before start.
/// Unlike retransmission, even an exact duplicate inside a snapshot is bad.
pub(super) fn validate(room: &Timeline) -> Result<(), Fault> {
    audience(room)?;
    match room.status.as_str() {
        "open" | "closed" if room.messages.is_empty() => return Ok(()),
        "active" | "closed" if room.members.len() >= 2 => {}
        _ => return Err(Fault::Invalid),
    }
    if room.messages.len() > MAX_MESSAGES {
        return Err(Fault::Limited);
    }
    let mut usage = Usage::default();
    let mut seen: HashMap<&str, (&Message, bool)> = HashMap::with_capacity(room.messages.len());
    for msg in &room.messages {
        if let Some(parent) = msg.reply_to.as_deref() {
            let (_, answered) = seen.get_mut(parent).ok_or(Fault::Invalid)?;
            if *answered {
                return Err(Fault::Conflict);
            }
            *answered = true;
        }
        transition(&room.members, msg, |id| seen.get(id).map(|&(m, _)| m))?;
        if seen.insert(&msg.id, (msg, false)).is_some() {
            return Err(Fault::Conflict);
        }
        usage.record(msg)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOST: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const GUEST: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const OTHER: &str = "cccccccccccccccccccccccccccccccc";

    fn room() -> Timeline {
        Timeline {
            id: "dddddddddddddddddddddddddddddddd".into(),
            title: "Trip".into(),
            host: HOST.into(),
            status: "active".into(),
            members: [HOST, GUEST, OTHER]
                .into_iter()
                .map(|id| Member {
                    id: id.into(),
                    name: "Robin".into(),
                    bot: (id != OTHER).then(|| "봇".repeat(64)),
                    allow_bots: id == GUEST,
                })
                .collect(),
            messages: Vec::new(),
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
            can_send(&room, HOST, Some(GUEST), true),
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
