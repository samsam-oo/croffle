//! Who answers a message in a group chat.
//!
//! A group is a session whose `members` lists 2 to 64 bots, its lead
//! (`sessions.bot_id`) among them; a direct chat has none. A message is
//! addressed when it starts, after leading whitespace, with one or
//! more whitespace-separated mentions, each followed by whitespace or the
//! end: `@Name` addresses the member of that exact (case-sensitive) name,
//! the longest name when several match; `@#<bot ID>` the member with that
//! ID; and `@all` (exactly, lowercase) every member, the lead first, so a
//! member named `all`, or a name `all` followed by whitespace begins, is
//! reached by ID. Every addressed member answers once, in order of first
//! mention. A leading mention that names no member, or names two members
//! alike, is `Invalid`; a mention after the first other word is just text.
//! The text after the mentions is what each member is asked: a node command
//! in it is parsed and approved as in a direct chat, while the stored
//! message keeps the mentions.
//!
//! A message that starts with no mention goes to the lead.
//!
//! A member that alone answers a message brings other members in for it
//! once ([`brought_in`]): those its successful reply mentions when it
//! starts the same way, followed by a nonblank question, and those it
//! called with `/room call` while it ran ([`crate::ai::tools::Calls`]).
//! Any other reply text, a mention of no single member included, is just
//! text.

use sqlx::PgPool;

use crate::Fault;

/// Whom a message is for, as [`responder`] finds.
pub(super) struct Responder<'a> {
    /// The distinct bots it addresses, in order and never empty: a direct
    /// chat's own bot, a group's named members, or its lead alone for an
    /// unaddressed message.
    pub(super) bots: Vec<i64>,
    /// What they are asked: the text after its leading mentions, or all of
    /// it without one.
    pub(super) command: &'a str,
    /// Whether the chat is a group.
    pub(super) group: bool,
    /// Whether the chat still waits for an automatic title.
    pub(super) unnamed: bool,
}

/// Whether `text` starts as a group message or reply with mentions does.
pub(crate) fn mentions(text: &str) -> bool {
    text.trim_start().starts_with('@')
}

/// Whom `text` in `session` is for. `Invalid` for an unknown session, one
/// that only holds a channel conversation, or a leading mention that
/// addresses no single member.
pub(super) async fn responder<'a>(
    pool: &PgPool,
    session: i64,
    text: &'a str,
) -> Result<Responder<'a>, Fault> {
    let (lead, members, unnamed): (i64, Vec<i64>, bool) = sqlx::query_as(
        "SELECT bot_id, members, auto_title FROM croffle.sessions \
         WHERE id = $1 AND NOT channel_only",
    )
    .bind(session)
    .fetch_optional(pool)
    .await?
    .ok_or(Fault::Invalid)?;
    if members.is_empty() || !mentions(text) {
        return Ok(Responder {
            bots: vec![lead],
            command: text,
            group: !members.is_empty(),
            unnamed,
        });
    }
    let (bots, command) = targets(text, lead, &named(pool, &members).await?)?;
    Ok(Responder {
        bots,
        command,
        group: true,
        unnamed,
    })
}

/// The other members of group `session` that member `bot` brings in, each
/// once: first those `reply`, its reply, asks by starting with their
/// mentions and a nonblank question, then those it `called`. Empty in a
/// direct chat.
pub(super) async fn brought_in(
    pool: &PgPool,
    session: i64,
    bot: i64,
    reply: &str,
    called: &[i64],
) -> Result<Vec<i64>, Fault> {
    if called.is_empty() && !mentions(reply) {
        return Ok(Vec::new());
    }
    Ok(match group(pool, session).await? {
        Some((lead, named)) => brought_in_among(reply, called, bot, lead, &named),
        None => Vec::new(),
    })
}

/// The ID and name of each member of group `session` other than `bot`, the
/// lead first; `None` for a direct chat.
pub(crate) async fn others(
    pool: &PgPool,
    session: i64,
    bot: i64,
) -> Result<Option<Vec<(i64, String)>>, Fault> {
    Ok(group(pool, session).await?.map(|(lead, mut named)| {
        named.retain(|(id, _)| *id != bot);
        named.sort_by_key(|(id, _)| *id != lead);
        named
    }))
}

/// The lead of group `session` and the ID and name of each member; `None`
/// for a direct chat.
async fn group(pool: &PgPool, session: i64) -> Result<Option<(i64, Vec<(i64, String)>)>, Fault> {
    let group: Option<(i64, Vec<i64>)> = sqlx::query_as(
        "SELECT bot_id, members FROM croffle.sessions \
         WHERE id = $1 AND cardinality(members) > 0",
    )
    .bind(session)
    .fetch_optional(pool)
    .await?;
    Ok(match group {
        Some((lead, members)) => Some((lead, named(pool, &members).await?)),
        None => None,
    })
}

/// The ID and name of each of `members`, in their order.
async fn named(pool: &PgPool, members: &[i64]) -> Result<Vec<(i64, String)>, Fault> {
    Ok(sqlx::query_as(
        "SELECT b.id, b.name FROM unnest($1::bigint[]) WITH ORDINALITY AS m(id, n) \
         JOIN croffle.bots b ON b.id = m.id ORDER BY m.n",
    )
    .bind(members)
    .fetch_all(pool)
    .await?)
}

/// [`brought_in`] among `named`, the group of `lead`.
fn brought_in_among(
    reply: &str,
    called: &[i64],
    bot: i64,
    lead: i64,
    named: &[(i64, String)],
) -> Vec<i64> {
    let mut ids = match targets(reply, lead, named) {
        Ok((ids, question)) if !question.trim().is_empty() => ids,
        _ => Vec::new(),
    };
    for id in called {
        if !ids.contains(id) && named.iter().any(|(member, _)| member == id) {
            ids.push(*id);
        }
    }
    ids.retain(|id| *id != bot);
    ids
}

/// The members of the group `named` (each member's ID and name, `lead`
/// among them) that the leading mentions of `text` address, as the module
/// docs describe, with the text after them; none without a mention.
pub(super) fn targets<'a>(
    text: &'a str,
    lead: i64,
    named: &[(i64, String)],
) -> Result<(Vec<i64>, &'a str), Fault> {
    let mut rest = text.trim_start();
    let mut ids: Vec<i64> = Vec::new();
    let mut add = |id: i64| {
        if !ids.contains(&id) {
            ids.push(id);
        }
    };
    while let Some(mention) = rest.strip_prefix('@') {
        let (addressed, after) = addressee(mention, named).ok_or(Fault::Invalid)?;
        match addressed {
            Addressed::All => {
                add(lead);
                named.iter().for_each(|(id, _)| add(*id));
            }
            Addressed::One(id) => add(id),
        }
        rest = after.trim_start();
    }
    Ok((ids, rest))
}

/// Whom one mention addresses.
#[derive(Debug, PartialEq)]
enum Addressed {
    /// `@all`: every member.
    All,
    One(i64),
}

/// Whom `mention` (text after a leading `@`) addresses, and the text after
/// the mention.
fn addressee<'a>(mention: &'a str, members: &[(i64, String)]) -> Option<(Addressed, &'a str)> {
    let ends = |rest: &str| rest.chars().next().is_none_or(char::is_whitespace);
    if let Some(rest) = mention.strip_prefix("all").filter(|rest| ends(rest)) {
        return Some((Addressed::All, rest));
    }
    if let Some(digits) = mention.strip_prefix('#') {
        let len = digits
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(digits.len());
        if len > 0 && ends(&digits[len..]) {
            let id: i64 = digits[..len].parse().ok()?;
            return members
                .iter()
                .any(|(member, _)| *member == id)
                .then_some((Addressed::One(id), &digits[len..]));
        }
    }
    let mut best: Option<(usize, i64)> = None;
    let mut tied = false;
    for (id, name) in members {
        let Some(rest) = mention.strip_prefix(name.as_str()) else {
            continue;
        };
        if name.is_empty() || !ends(rest) {
            continue;
        }
        match best {
            Some((longest, _)) if longest > name.len() => {}
            Some((longest, _)) if longest == name.len() => tied = true,
            _ => {
                best = Some((name.len(), *id));
                tied = false;
            }
        }
    }
    match best {
        Some((len, id)) if !tied => Some((Addressed::One(id), &mention[len..])),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lead 1.
    fn members() -> Vec<(i64, String)> {
        vec![
            (3, "Twin".to_owned()),
            (1, "Al".to_owned()),
            (2, "Al Bo".to_owned()),
            (4, "Twin".to_owned()),
            (5, "all".to_owned()),
            (6, "all x".to_owned()),
            (7, "가나".to_owned()),
        ]
    }

    fn id(mention: &str) -> Option<i64> {
        match addressee(mention, &members()) {
            Some((Addressed::One(id), _)) => Some(id),
            _ => None,
        }
    }

    fn to(text: &str) -> Result<(Vec<i64>, &str), Fault> {
        targets(text, 1, &members())
    }

    #[test]
    fn longest_exact_name_followed_by_whitespace_or_end_wins() {
        assert_eq!(id("Al hi"), Some(1));
        assert_eq!(id("Al"), Some(1));
        assert_eq!(id("Al Bo\nhi"), Some(2));
        assert_eq!(id("Al Box"), Some(1));
        assert_eq!(id("Alx hi"), None);
        assert_eq!(id("al hi"), None);
        assert_eq!(id(" Al"), None);
        assert_eq!(id("가나\u{3000}안녕"), Some(7));
        assert_eq!(
            addressee("Al Bo what?", &members()),
            Some((Addressed::One(2), " what?"))
        );
    }

    #[test]
    fn equal_names_need_the_numeric_form() {
        assert_eq!(id("Twin hi"), None);
        assert_eq!(id("#4 hi"), Some(4));
        assert_eq!(id("#4"), Some(4));
        assert_eq!(id("#5 hi"), Some(5));
        assert_eq!(id("#8 hi"), None);
        assert_eq!(id("#4x"), None);
        assert_eq!(id("#99999999999999999999 hi"), None);
    }

    #[test]
    fn reserved_all_beats_names_it_begins() {
        assert_eq!(addressee("all", &members()), Some((Addressed::All, "")));
        assert_eq!(
            addressee("all x hi", &members()),
            Some((Addressed::All, " x hi"))
        );
        assert_eq!(id("All hi"), None);
        assert_eq!(addressee("allx hi", &members()), None);
    }

    #[test]
    fn only_leading_mentions_address_anyone() {
        assert_eq!(to("  hi @Al"), Ok((vec![], "hi @Al")));
        assert_eq!(to(""), Ok((vec![], "")));
        for (text, leading) in [
            ("@Al hi", true),
            (" \n\u{3000}@Al hi", true),
            ("hi @Al", false),
            ("", false),
        ] {
            assert_eq!(mentions(text), leading, "{text:?}");
        }
    }

    #[test]
    fn leading_mentions_address_each_member_once_in_order() {
        assert_eq!(to(" @Al Bo hi"), Ok((vec![2], "hi")));
        assert_eq!(
            to("@#4\n@Al Bo  @#4 @Al hi @#3"),
            Ok((vec![4, 2, 1], "hi @#3"))
        );
        assert_eq!(to("@가나\u{3000}@Al"), Ok((vec![7, 1], "")));
        assert_eq!(to("@all hi"), Ok((vec![1, 3, 2, 4, 5, 6, 7], "hi")));
        assert_eq!(to("@#4 @all @Al hi"), Ok((vec![4, 1, 3, 2, 5, 6, 7], "hi")));
    }

    #[test]
    fn any_unaddressed_leading_mention_is_invalid() {
        assert_eq!(to("@Al @Zed hi"), Err(Fault::Invalid));
        assert_eq!(to("@Twin hi"), Err(Fault::Invalid));
        assert_eq!(to("@Al @Twin hi"), Err(Fault::Invalid));
        assert_eq!(to("@Al@#4 hi"), Err(Fault::Invalid));
        assert_eq!(to("@ hi"), Err(Fault::Invalid));
        assert_eq!(to("@#8 hi"), Err(Fault::Invalid));
    }

    #[test]
    fn a_reply_asks_other_members_with_a_question() {
        let members = members();
        let asked = |reply: &str, bot: i64| brought_in_among(reply, &[], bot, 1, &members);
        assert_eq!(asked("@Al Bo what do you do?", 1), vec![2]);
        assert_eq!(asked("  @Al\nwhat do you do?", 3), vec![1]);
        assert_eq!(asked("@#4 @Al @#4 what do you do?", 3), vec![4, 1]);
        // Itself is skipped, also from `@all`.
        assert_eq!(asked("@Al Bo @Al what do you do?", 2), vec![1]);
        assert_eq!(asked("@all what do you do?", 1), vec![3, 2, 4, 5, 6, 7]);
        assert!(asked("@#3 what do you do?", 3).is_empty());
        // A bare mention, or one with only whitespace after it, asks nothing.
        assert!(asked("@Al Bo", 1).is_empty());
        assert!(asked("@#4 @Al \n\t", 3).is_empty());
        // Nobody, or two members alike, anywhere among the mentions.
        assert!(asked("@Zed what do you do?", 1).is_empty());
        assert!(asked("@Al @Twin what do you do?", 3).is_empty());
        assert!(asked("@Alx what do you do?", 3).is_empty());
        // Only leading mentions ask.
        assert!(asked("Let me ask. @Al what do you do?", 3).is_empty());
        assert!(asked("", 3).is_empty());
    }

    #[test]
    fn calls_join_the_asked_members_each_once() {
        let members = members();
        let brought = |reply: &str, called: &[i64]| brought_in_among(reply, called, 1, 1, &members);
        assert_eq!(brought("The dates are mine.", &[4, 2]), vec![4, 2]);
        assert_eq!(brought("@Al Bo and you?", &[4, 2]), vec![2, 4]);
        // Mentions that ask nobody leave the calls alone.
        assert_eq!(brought("@Zed and you?", &[4]), vec![4]);
        assert_eq!(brought("@Al Bo", &[4]), vec![4]);
        // Neither the caller nor one that is no member any more.
        assert_eq!(brought("Hi", &[1, 9, 4]), vec![4]);
    }
}
