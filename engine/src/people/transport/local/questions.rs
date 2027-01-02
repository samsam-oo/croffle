//! The directory's side of a question that a bot asks a friend's bot for its
//! owner: where it can go, who would read it there, and posting it.
//!
//! It goes to a private chat between that person and that one bot, of which
//! there can be several, as their own post. Or it goes to a room where both bots
//! take part, as a post of the asking bot, which everyone there reads.

use std::borrow::Cow;
use std::collections::HashMap;

use croffle_engine_core::text::chat_links;

use sqlx::types::Json;
use sqlx::{PgConnection, PgExecutor, Postgres, Transaction};

use super::{
    Authority, ChatMode, Fault, Member, Message, Opening, Publication, RoomBot, append_as, current,
    lock_users, open,
};
use crate::accounts::social::handle_prefix;

/// Where a question to `bot` of `friend` can go.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub(crate) struct Place {
    pub(crate) room: String,
    pub(crate) friend: String,
    pub(crate) bot: i64,
    pub(crate) title: String,
    /// The time of the last post, or of the chat without one, in UTC.
    pub(crate) last: String,
}

macro_rules! last {
    () => {
        "to_char(greatest(r.created_at, \
             to_timestamp(r.sent_at[croffle.room_last_post(r.timeline, r.past, r.past_count)] / 1000.0)) AT TIME ZONE 'UTC', \
             'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')"
    };
}

/// The open private chats of `me` with one bot of a friend each, those used
/// last first.
pub(crate) async fn private_chats<'e>(
    db: impl PgExecutor<'e>,
    me: &str,
) -> Result<Vec<Place>, Fault> {
    #[derive(sqlx::FromRow)]
    struct PrivatePlace {
        #[sqlx(flatten)]
        place: Place,
        fallback: String,
    }
    let places: Vec<PrivatePlace> = sqlx::query_as(concat!(
        "SELECT r.id AS room, b.user_id AS friend, b.bot_id AS bot, \
             r.timeline->>'title' AS fallback, \
             croffle.asked_title(croffle.room_document(r.timeline, r.past)) AS title, ",
        last!(),
        " AS last FROM croffle.local_members a \
         JOIN croffle.local_rooms r ON r.id = a.room AND r.status = 'active' \
             AND r.timeline->>'direct' IS NOT NULL \
         JOIN croffle.local_members b ON b.room = a.room AND b.user_id <> a.user_id \
             AND cardinality(b.bot_ids) = 1 \
         WHERE a.user_id = $1 AND a.bot_id IS NULL AND NOT a.departed AND NOT b.departed \
         ORDER BY greatest(r.created_at, to_timestamp( \
             r.sent_at[croffle.room_last_post(r.timeline, r.past, r.past_count)] / 1000.0)) DESC, r.created_at DESC, r.id",
    ))
    .bind(me)
    .fetch_all(db)
    .await?;
    Ok(places
        .into_iter()
        .map(|mut row| {
            private_title(&mut row.place.title, row.fallback);
            row.place
        })
        .collect())
}

/// asked_title already bounds the first-question source in SQL. Its fallback
/// is the literal room title, also returned unchanged for a manually named room.
fn private_title(title: &mut String, fallback: String) {
    if *title == fallback {
        return;
    }
    // The SQL title is trimmed after cutting 80 characters of collapsed text.
    let shown = if title.chars().nth(78).is_some() {
        chat_links::prefix(title)
    } else {
        chat_links::titles(title)
    };
    match shown {
        Cow::Borrowed(text) => title.truncate(text.trim_end().len()),
        Cow::Owned(text) => *title = text,
    }
    if title.is_empty() {
        *title = fallback;
    }
}

/// The open rooms where the bot `own` of `me` takes part, once for each bot of
/// somebody else there.
pub(crate) async fn shared_rooms<'e>(
    db: impl PgExecutor<'e>,
    me: &str,
    own: i64,
) -> Result<Vec<Place>, Fault> {
    Ok(sqlx::query_as(concat!(
        "SELECT r.id AS room, b.user_id AS friend, bot, r.timeline->>'title' AS title, ",
        last!(),
        " AS last FROM croffle.local_members a \
         JOIN croffle.local_rooms r ON r.id = a.room AND r.status = 'active' \
             AND r.timeline->>'direct' IS NULL \
         JOIN croffle.local_members b ON b.room = a.room AND b.user_id <> a.user_id \
         CROSS JOIN LATERAL unnest(b.bot_ids) bot \
         WHERE a.user_id = $1 AND $2 = ANY (a.bot_ids) AND NOT a.departed AND NOT b.departed \
         ORDER BY greatest(r.created_at, to_timestamp( \
             r.sent_at[croffle.room_last_post(r.timeline, r.past, r.past_count)] / 1000.0)) DESC, r.created_at DESC, r.id, b.user_id, bot",
    ))
    .bind(me)
    .bind(own)
    .fetch_all(db)
    .await?)
}

/// A question of the bot `own` of `me` to `bot` of `friend`.
pub(crate) struct Ask<'a> {
    pub(crate) me: &'a str,
    pub(crate) own: i64,
    pub(crate) friend: &'a str,
    pub(crate) bot: i64,
    pub(crate) text: &'a str,
}

pub(crate) enum Spot {
    /// A private chat to open under this ID.
    New(String),
    Private(String),
    /// Others read it there.
    Room(String),
}

fn bot_name(member: &Member, id: i64) -> Option<&str> {
    match &member.bot {
        Some(name) => Some(name),
        None => member
            .bots
            .iter()
            .find(|bot| bot.id == id)
            .map(|RoomBot { name, .. }| name.as_str()),
    }
}

/// What the asker approves before `ask` goes to `room`: the chat, everyone who
/// will read the question and its answer there, and the exact text. All of it
/// comes from the room itself, which stays locked until `db` commits, so an
/// equal text means that nobody came or went since.
pub(crate) async fn review(
    db: &mut PgConnection,
    room: &str,
    ask: &Ask<'_>,
) -> Result<String, Fault> {
    let (Json(timeline), _) = current(db, room).await?;
    let present: Vec<&Member> = timeline
        .members
        .iter()
        .filter(|member| member.left_after.is_none())
        .collect();
    let ids: Vec<&str> = present.iter().map(|member| member.id.as_str()).collect();
    let handles: Vec<(String, String)> =
        sqlx::query_as("SELECT id, username FROM croffle.social_people WHERE id = ANY ($1)")
            .bind(&ids)
            .fetch_all(db)
            .await?;
    let handles: HashMap<String, String> = handles.into_iter().collect();
    let handle = |id: &str| match handles.get(id) {
        Some(handle) => format!("{}{handle}", handle_prefix(handle)),
        None => String::from("unknown"),
    };
    let speaker = |user: &str, bot: i64| {
        let member = present.iter().find(|member| member.id == user);
        let name = member.and_then(|member| bot_name(member, bot));
        name.map(|name| format!("{} · {name:?} (#{bot})", handle(user)))
            .ok_or(Fault::Conflict)
    };
    let readers: Vec<String> = present
        .iter()
        .filter(|member| member.id != ask.me)
        .map(|member| format!("{:?} ({})", member.name, handle(&member.id)))
        .collect();
    Ok(format!(
        "Post this question in the chat {:?}?\nEveryone there will see it and the answer: {}\n\
         From: {}\nTo: {}\n\n{}",
        timeline.title,
        readers.join(", "),
        speaker(ask.me, ask.own)?,
        speaker(ask.friend, ask.bot)?,
        ask.text,
    ))
}

/// Posts the approved `ask` under the ID `post`.
/// `reviewed` is what [`review`] said of a room; the caller holds the approving
/// device and has checked the approval of that text.
pub(crate) async fn ask(
    tx: &mut Transaction<'_, Postgres>,
    ask: &Ask<'_>,
    spot: &Spot,
    post: String,
    reviewed: &str,
) -> Result<(), Fault> {
    // As for any chat with someone, so that a change to the friendship or the
    // sharing of the bot comes before or after this.
    let mut users = [ask.me, ask.friend];
    users.sort_unstable();
    lock_users(tx, &users).await?;
    let mut message = Message::question(
        ask.me.to_owned(),
        Some(ask.friend.to_owned()),
        ask.text.to_owned(),
        matches!(spot, Spot::Room(_)),
    )?;
    message.id = post;
    let room = match spot {
        Spot::New(id) => {
            let opening = Opening {
                id: id.clone(),
                members: vec![(ask.friend.to_owned(), vec![ask.bot])],
                bot_ids: Vec::new(),
                title: String::new(),
                mode: ChatMode::Question,
                owned: Vec::new(),
            };
            open(tx, ask.me.to_owned(), opening).await?;
            id
        }
        Spot::Private(id) => {
            let (Json(timeline), _) = current(tx, id).await?;
            if !timeline.direct || seats(tx, id).await? != roster(ask) {
                return Err(Fault::Conflict);
            }
            id
        }
        Spot::Room(id) => {
            if review(tx, id, ask).await? != reviewed {
                return Err(Fault::Conflict);
            }
            // The only bot of someone is addressed without its number.
            for (user, bots) in seats(tx, id).await? {
                if bots.len() > 1 && user == ask.me {
                    message.author_bot = Some(ask.own);
                }
                if bots.len() > 1 && user == ask.friend {
                    message.target_bot = Some(ask.bot);
                }
            }
            id
        }
    };
    append_as(
        tx,
        room,
        ask.me,
        Authority::Proposal,
        Publication::Single(message.into()),
        None,
    )
    .await
}

async fn seats(db: &mut PgConnection, room: &str) -> Result<Vec<(String, Vec<i64>)>, Fault> {
    Ok(sqlx::query_as(
        "SELECT user_id, bot_ids FROM croffle.local_members WHERE room = $1 AND NOT departed \
         ORDER BY user_id COLLATE \"C\"",
    )
    .bind(room)
    .fetch_all(db)
    .await?)
}

/// Who is in a private chat for `ask`.
fn roster(ask: &Ask<'_>) -> Vec<(String, Vec<i64>)> {
    let mut seats = vec![
        (ask.me.to_owned(), Vec::new()),
        (ask.friend.to_owned(), vec![ask.bot]),
    ];
    seats.sort_unstable();
    seats
}

/// Whether the directory has the post `id` in `room`.
pub(in crate::people) async fn posted<'e>(
    db: impl PgExecutor<'e>,
    room: &str,
    id: &str,
) -> Result<bool, Fault> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.local_rooms WHERE id = $1 \
         AND croffle.room_document(timeline, past)->'messages' @> jsonb_build_array(jsonb_build_object('id', $2::text)))",
    )
    .bind(room)
    .bind(id)
    .fetch_one(db)
    .await?)
}

#[cfg(test)]
mod title_tests {
    use super::private_title;

    #[test]
    fn clipped_private_titles_fall_back_but_manual_titles_stay_literal() {
        for (source, fallback, expected) in [
            ("#[42:unfinished", "Guide", "#[42:unfinished"),
            ("C#", "Guide", "C#"),
            ("#[42:%23%5B9:inner%5D]", "Guide", "##[9:inner]"),
            ("#[42:manual]", "#[42:manual]", "#[42:manual]"),
            ("#[01:literal]", "Guide", "#[01:literal]"),
            ("#[42:a\nb]", "Guide", "#[42:a\nb]"),
        ] {
            let mut title = source.to_owned();
            private_title(&mut title, fallback.to_owned());
            assert_eq!(title, expected, "{source}");
        }
        for (start, expected) in [("", "Guide"), ("Bring ", "Bring")] {
            let mut title = format!("{start}#[42:{}", "긴".repeat(75 - start.len()));
            private_title(&mut title, "Guide".to_owned());
            assert_eq!(title, expected);
        }
    }
}
