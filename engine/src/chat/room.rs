//! Who answers a message in a chat.
//!
//! A direct chat has one bot of its own (`sessions.bot_id`); a group is a
//! session whose `members` lists 2 to 64 bots, its lead (the same column)
//! among them. A message may also name any other bot of the account, a
//! *guest*, which answers that message in the chat without joining it.
//!
//! A message is addressed when it starts, after leading whitespace, with one
//! or more whitespace-separated mentions, each followed by whitespace or the
//! end: `@Name` addresses the bot of that exact (case-sensitive) name, the
//! longest name of all when several match, and between bots of that name the
//! chat's own one; `@#<bot ID>` the bot with that ID; and `@all` (exactly,
//! lowercase) every member of a group, the lead first, so a bot named `all`,
//! or a name `all` followed by whitespace begins, is reached by ID. A mention
//! names nobody when no name matches, or the longest one is that of several
//! own bots, or of no own bot and several others. Every addressed bot answers
//! once, in order of first mention, but a direct chat's own bot always comes
//! first. A mention after the first other word is just text. The text after
//! the mentions is what each bot is asked: a node command in it is parsed and
//! approved as in the bot's own chat, while the stored message keeps the
//! mentions.
//!
//! In a group a leading mention that names nobody is `Invalid`. A direct
//! chat refuses none: there its leading mentions end at the first `@` that
//! names nobody, `@all` included, and the rest is the message. What an app
//! connected to a direct chat takes part in has no mentions at all: a message
//! it sends, and any in its own chat (`sessions.connected_app`).
//!
//! A message that names nobody goes to the lead or the direct chat's bot.
//!
//! A member that alone answers a message brings other members in for it
//! once ([`brought_in`]): those its successful reply mentions when it
//! starts the same way, followed by a nonblank question, and those it
//! called with `/room call` while it ran ([`crate::ai::tools::Calls`]).
//! Any other reply text, a mention of no single member included, is just
//! text. A reply never names a guest, and a guest brings in nobody.

use sqlx::PgPool;

use crate::Fault;

/// Whom a message is for, as [`responder`] finds.
pub(super) struct Responder<'a> {
    /// The distinct bots it addresses, in order and never empty: the named
    /// ones, a direct chat's own bot first, or the chat's own bot or lead
    /// alone for an unaddressed message.
    pub(super) bots: Vec<i64>,
    /// What they are asked: the text after its leading mentions, or all of
    /// it without one.
    pub(super) command: &'a str,
    /// Those of `bots` that are guests.
    pub(super) guests: Vec<i64>,
    /// Whether each of `bots` answers with its own saved model alone: in a
    /// group, and wherever a guest is named.
    pub(super) own_models: bool,
    /// Whether the chat still waits for an automatic title.
    pub(super) unnamed: bool,
}

/// Whether `text` starts as a message or reply with mentions does.
pub(crate) fn mentions(text: &str) -> bool {
    text.trim_start().starts_with('@')
}

/// Whom `text` in `session` is for; `app` when a connected app sent it.
/// `Invalid` for an unknown session, one that only holds a channel
/// conversation, or in a group a leading mention that names nobody.
pub(super) async fn responder<'a>(
    pool: &PgPool,
    session: i64,
    text: &'a str,
    app: bool,
) -> Result<Responder<'a>, Fault> {
    let (lead, members, unnamed, app_chat): (i64, Vec<i64>, bool, bool) = sqlx::query_as(
        "SELECT bot_id, members, auto_title, connected_app FROM croffle.sessions \
         WHERE id = $1 AND NOT channel_only",
    )
    .bind(session)
    .fetch_optional(pool)
    .await?
    .ok_or(Fault::Invalid)?;
    let (mut bots, command) = if mentions(text) && !app && !app_chat {
        let names: Vec<(i64, String)> = sqlx::query_as("SELECT id, name FROM croffle.bots")
            .fetch_all(pool)
            .await?;
        let names = names.iter().map(|(id, name)| (*id, name.as_str()));
        Roster::new(lead, &members, names).addressed(text)?
    } else {
        (Vec::new(), text)
    };
    if bots.is_empty() {
        bots.push(lead);
    }
    let mut guests = bots.clone();
    guests.retain(|id| *id != lead && !members.contains(id));
    Ok(Responder {
        own_models: !members.is_empty() || !guests.is_empty(),
        bots,
        command,
        guests,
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
    let members = Roster {
        lead,
        group: true,
        own: named
            .iter()
            .map(|(id, name)| (*id, name.as_str()))
            .collect(),
        others: Vec::new(),
    };
    let mut ids = match members.addressed(reply) {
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

/// The bots a mention in one chat may name, each with its ID and name.
pub(super) struct Roster<'n> {
    lead: i64,
    group: bool,
    /// The members of a group, or the one bot of a direct chat.
    own: Vec<(i64, &'n str)>,
    /// The guests the chat may get.
    others: Vec<(i64, &'n str)>,
}

impl<'n> Roster<'n> {
    /// For the chat of `lead` and, in a group, `members`; `names` are those
    /// of every bot of the account.
    pub(super) fn new(
        lead: i64,
        members: &[i64],
        names: impl IntoIterator<Item = (i64, &'n str)>,
    ) -> Self {
        let place = |id: i64| match members {
            [] => (id == lead).then_some(0),
            members => members.iter().position(|member| *member == id),
        };
        let (mut own, others): (Vec<_>, Vec<_>) =
            names.into_iter().partition(|(id, _)| place(*id).is_some());
        own.sort_by_key(|(id, _)| place(*id));
        Self {
            lead,
            group: !members.is_empty(),
            own,
            others,
        }
    }

    /// The bots that the leading mentions of `text` address, as the module
    /// docs describe, with the text after them: none, with all of `text`,
    /// when it names nobody. Only a group refuses a leading mention.
    pub(super) fn addressed<'a>(&self, text: &'a str) -> Result<(Vec<i64>, &'a str), Fault> {
        let mut rest = text.trim_start();
        let mut ids: Vec<i64> = Vec::new();
        let mut add = |id: i64| {
            if !ids.contains(&id) {
                ids.push(id);
            }
        };
        while let Some(mention) = rest.strip_prefix('@') {
            let after = match self.addressee(mention) {
                Some((Addressed::All, after)) if self.group => {
                    add(self.lead);
                    self.own.iter().for_each(|(id, _)| add(*id));
                    after
                }
                Some((Addressed::One(id), after)) => {
                    add(id);
                    after
                }
                _ if self.group => return Err(Fault::Invalid),
                _ => break,
            };
            rest = after.trim_start();
        }
        if ids.is_empty() {
            return Ok((ids, text));
        }
        if !self.group {
            // Its turn alone resumes and stores the chat's provider session.
            ids.sort_by_key(|id| *id != self.lead);
        }
        Ok((ids, rest))
    }

    /// Whom `mention` (text after a leading `@`) addresses, and the text
    /// after the mention.
    fn addressee<'a>(&self, mention: &'a str) -> Option<(Addressed, &'a str)> {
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
                return self
                    .own
                    .iter()
                    .chain(&self.others)
                    .any(|(bot, _)| *bot == id)
                    .then_some((Addressed::One(id), &digits[len..]));
            }
        }
        // The longest name among `bots` with the bots that have it.
        let longest = |bots: &[(i64, &str)]| {
            let mut best: (usize, Vec<i64>) = (0, Vec::new());
            for (id, name) in bots {
                if name.len() < best.0.max(1) || !mention.strip_prefix(name).is_some_and(ends) {
                    continue;
                }
                if name.len() > best.0 {
                    best = (name.len(), Vec::new());
                }
                best.1.push(*id);
            }
            best
        };
        let (own, others) = (longest(&self.own), longest(&self.others));
        let (len, ids) = if others.0 > own.0 { others } else { own };
        match ids.as_slice() {
            [id] => Some((Addressed::One(*id), &mention[len..])),
            _ => None,
        }
    }
}

/// Whom one mention addresses.
#[derive(Debug, PartialEq)]
enum Addressed {
    /// `@all`: every member of a group.
    All,
    One(i64),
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

    fn addressee(mention: &str) -> Option<(Addressed, &str)> {
        let named = members();
        let names = named.iter().map(|(id, name)| (*id, name.as_str()));
        Roster::new(1, &[3, 1, 2, 4, 5, 6, 7], names).addressee(mention)
    }

    fn id(mention: &str) -> Option<i64> {
        match addressee(mention) {
            Some((Addressed::One(id), _)) => Some(id),
            _ => None,
        }
    }

    fn to(text: &str) -> Result<(Vec<i64>, &str), Fault> {
        let named = members();
        let names = named.iter().map(|(id, name)| (*id, name.as_str()));
        Roster::new(1, &[3, 1, 2, 4, 5, 6, 7], names).addressed(text)
    }

    /// Every bot of an account, in no useful order.
    const ACCOUNT: [(i64, &str); 11] = [
        (9, "Scout"),
        (3, "Bea"),
        (1, "Al"),
        (4, "Bea"),
        (5, "Bea Two"),
        (6, "Twin"),
        (7, "Twin"),
        (8, "all"),
        (2, "가나"),
        (10, "가나 다"),
        (11, "Scout"),
    ];

    /// `text` in the direct chat of bot 1, `Al`.
    fn direct(text: &str) -> (Vec<i64>, &str) {
        Roster::new(1, &[], ACCOUNT)
            .addressed(text)
            .expect("a direct chat refuses nothing")
    }

    /// `text` in the group of bots 9 (`Scout`), its lead, 1, and 3 (`Bea`).
    fn group(text: &str) -> Result<(Vec<i64>, &str), Fault> {
        Roster::new(9, &[1, 9, 3], ACCOUNT).addressed(text)
    }

    #[test]
    fn a_direct_chat_names_its_own_bot_first_and_any_guest() {
        for (text, bots, command) in [
            ("@Bea Two hi", vec![5], "hi"),
            ("@#4 hi", vec![4], "hi"),
            ("  @가나 다\u{3000}안녕", vec![10], "안녕"),
            ("@가나 안녕", vec![2], "안녕"),
            ("@#4 @가나 @Al 같이 봐줘", vec![1, 4, 2], "같이 봐줘"),
            ("@가나 @#4 @가나 hi @Al", vec![2, 4], "hi @Al"),
            ("@Al hi", vec![1], "hi"),
            ("@가나 /run ls", vec![2], "/run ls"),
            ("@가나", vec![2], ""),
        ] {
            assert_eq!(direct(text), (bots, command), "{text:?}");
        }
    }

    #[test]
    fn a_direct_chat_reads_what_names_nobody_as_text() {
        for text in [
            "hi @가나",
            " @Zed hi",
            "@",
            "@ hi",
            "@Bea hi",
            "@Twin hi",
            "@가나다 hi",
            "@#99 hi",
            "@all hi",
            "@all @가나 hi",
        ] {
            assert_eq!(direct(text), (vec![], text), "{text:?}");
        }
        // The mentions before it still count.
        assert_eq!(direct("@가나  @Zed hi"), (vec![2], "@Zed hi"));
        assert_eq!(direct("@가나 @all hi"), (vec![2], "@all hi"));
        assert_eq!(direct("@가나 @Twin @Al"), (vec![2], "@Twin @Al"));
        assert_eq!(direct("@#8 hi"), (vec![8], "hi"));
    }

    #[test]
    fn a_group_names_guests_beside_its_members() {
        assert_eq!(group("@가나 다 hi"), Ok((vec![10], "hi")));
        assert_eq!(group("@가나 @Al hi"), Ok((vec![2, 1], "hi")));
        // One member has the name, whatever guests have it.
        assert_eq!(group("@Bea hi"), Ok((vec![3], "hi")));
        assert_eq!(group("@Scout hi"), Ok((vec![9], "hi")));
        // A guest's longer name still wins, and never joins `@all`.
        assert_eq!(group("@Bea Two hi"), Ok((vec![5], "hi")));
        assert_eq!(group("@all hi"), Ok((vec![9, 1, 3], "hi")));
        assert_eq!(group("@#4 @all hi"), Ok((vec![4, 9, 1, 3], "hi")));
        for text in ["@Twin hi", "@Al @Zed hi", "@가나다 hi", "@#99", "@ hi"] {
            assert_eq!(group(text), Err(Fault::Invalid), "{text:?}");
        }
        // Two members of the name name nobody, also beside no guest.
        assert_eq!(
            Roster::new(3, &[3, 4], ACCOUNT).addressed("@Bea hi"),
            Err(Fault::Invalid)
        );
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
            addressee("Al Bo what?"),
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
        assert_eq!(addressee("all"), Some((Addressed::All, "")));
        assert_eq!(addressee("all x hi"), Some((Addressed::All, " x hi")));
        assert_eq!(id("All hi"), None);
        assert_eq!(addressee("allx hi"), None);
    }

    #[test]
    fn only_leading_mentions_address_anyone() {
        assert_eq!(to("  hi @Al"), Ok((vec![], "  hi @Al")));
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
