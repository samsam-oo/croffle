//! The latest message of each listed chat, as `GET /api/chat/tree` shows it:
//! the newest user or assistant message (live or imported) that says or
//! shows anything.
//!
//! A reply stored in several events (`assistant_part`, then `assistant`) is
//! one message here: it has the cursor, sender, and time of its `assistant`
//! event. The app shows it as several where a step or a steering message
//! splits it; its text is the start of the last of these with words, by the
//! rule of notifications and Inbox ([`Reply`]), but with its Markdown, which
//! the app reads itself as in the messages it holds. A typed node action is
//! cut right after its verb and node, so that what was typed for a node stays
//! out of the list; leading mentions stay. Images the AI shows count as a
//! message of kind `assistant` with their caption, if any, as text; the end
//! of their reply takes over only if the reply has text. A message of files
//! alone counts too, with empty text.

use std::collections::HashMap;

use futures_util::TryStreamExt as _;
use serde::Serialize;
use sqlx::{Postgres, Row as _, Transaction};

use super::Chat;
use crate::chat::reply::{self, Reply};
use crate::chat::room;
use crate::events::posts;
use crate::text::chat_links;
use crate::{Fault, risk};

/// The newest post that people see in each chat with friends, up to `$3`, of
/// `$2` or all, with its first `$1` characters. The files of one to several
/// bots are at its first entry, which its edits name as well.
///
/// Both lookups walk back in `events_room_seq` and stop by their `LIMIT`: under
/// row security a bound that looks into `post`, or only calculates, is no range
/// of an index but a filter over the whole room.
const POSTS: &str = concat!(
    "SELECT s.id AS chat, m.cursor, m.author, m.author_bot, m.text, m.created_at_ms AS at, \
         m.image_count, m.file_count, m.clipped \
     FROM croffle.chat_sessions s CROSS JOIN LATERAL ( \
         SELECT e.cursor, e.author, e.author_bot, e.created_at_ms, \
             nullif(f.image_count, 0) AS image_count, nullif(f.file_count, 0) AS file_count, \
             left(body.text, $1) AS text, char_length(left(body.text, $1 + 1)) > $1 AS clipped \
         FROM croffle.chat_events e CROSS JOIN LATERAL ( \
             SELECT * FROM ( \
                 SELECT b.room_seq, b.post, b.image_count, b.file_count \
                 FROM croffle.chat_events b \
                 WHERE b.session_id = e.session_id AND b.room_seq > 0 \
                     AND b.room_seq <= e.room_seq \
                 ORDER BY b.room_seq DESC LIMIT CASE WHEN e.post ? 'batch' THEN 8 ELSE 1 END \
             ) b WHERE b.room_seq = e.room_seq OR b.post->>'batch' = e.post->>'batch' \
             ORDER BY b.room_seq LIMIT 1 \
         ) f CROSS JOIN LATERAL (SELECT ltrim(coalesce(",
    posts::edited!("s.id", "f.room_seq"),
    ", e.text), E' \\t\\r\\n') AS text) body \
         WHERE e.session_id = s.id AND e.room_seq > 0 AND e.cursor <= $3 AND ",
    posts::shown!("e"),
    " ORDER BY e.room_seq DESC LIMIT 1 \
     ) m WHERE s.room IS NOT NULL AND NOT s.channel_only AND ($2::bigint[] IS NULL OR s.id = ANY($2))",
);

/// Longest `text` of a message in the list, in characters.
const MAX_CHARS: usize = 120;
/// Bounded source characters: a 19-digit ID with one escaped label scalar
/// expands by at most 13 raw characters per displayed character. Leave a
/// full token of lookahead, also allowing whitespace to collapse.
const READ_CHARS: i32 = (MAX_CHARS * 13 + chat_links::MAX_TOKEN_CHARS) as i32;

/// The latest message of every listed chat that has one, by chat, with its
/// first `$1` characters. A `user` message that may be a node action comes
/// whole: only that tells whether it is one.
///
/// All lookups go by `events_session_cursor`. The events of one message are
/// stored together: walk back over only its matching `_part` events.
///
/// Where they start is a column, `before`, and not a subquery in the
/// comparison: row-level security keeps the index from using the latter, which
/// then reads the whole history of every chat.
const LATEST: &str = "\
    SELECT s.id AS chat, s.bot_id AS lead, s.members, \
        m.cursor, m.kind, m.bot_id, m.actor_id, m.created_at_ms, m.text, \
        m.image_count, m.file_count, m.clipped \
    FROM croffle.sessions s \
    CROSS JOIN LATERAL ( \
        SELECT e.cursor, CASE WHEN e.kind IN ('user', 'import_user') THEN 'user' \
            ELSE 'assistant' END AS kind, \
            e.bot_id, e.actor_id, e.created_at_ms, nullif(e.image_count, 0) AS image_count, \
            nullif(e.file_count, 0) AS file_count, \
            CASE WHEN e.kind = 'user' AND e.text ~ '/(run|read|write|computer)' THEN e.text \
                ELSE coalesce(head.text, '') END AS text, \
            CASE WHEN e.kind = 'user' AND e.text ~ '/(run|read|write|computer)' THEN false \
                ELSE coalesce(head.clipped, false) END AS clipped \
        FROM croffle.events e \
        CROSS JOIN LATERAL ( \
            SELECT coalesce(max(b.cursor), 0) AS cursor FROM ( \
                SELECT b.cursor FROM croffle.events b \
                WHERE b.session_id = s.id AND b.cursor < e.cursor \
                    AND NOT (b.kind = e.kind || '_part' AND b.bot_id = e.bot_id) \
                ORDER BY b.cursor DESC LIMIT 1 \
            ) b \
        ) before \
        LEFT JOIN LATERAL ( \
            SELECT left(ltrim(p.text, E' \\t\\r\\n'), $1) AS text, \
                char_length(left(ltrim(p.text, E' \\t\\r\\n'), $1 + 1)) > $1 AS clipped \
            FROM croffle.events p \
            WHERE p.session_id = s.id AND p.cursor <= e.cursor AND p.cursor > before.cursor \
                AND ltrim(p.text, E' \\t\\r\\n') <> '' \
            ORDER BY p.cursor LIMIT 1 \
        ) head ON true \
        WHERE e.session_id = s.id AND e.cursor <= $3 \
            AND e.kind IN ('user', 'assistant', 'assistant_images', \
            'import_user', 'import_assistant') \
            AND (head.text IS NOT NULL OR e.image_count > 0 OR e.file_count > 0) \
        ORDER BY e.cursor DESC LIMIT 1 \
    ) m \
    WHERE NOT s.channel_only AND ($2::bigint[] IS NULL OR s.id = ANY($2)) ORDER BY s.id";

/// The markers that split the replies ending at the cursors `$1`, each within
/// its own bot's turn, since members of a group answer in parallel. The
/// `ORDER BY` of the inner query keeps it a range of `events_session_cursor`
/// per reply.
const MARKERS: &str = concat!(
    "SELECT e.cursor AS reply, p.cursor, p.kind, p.text \
    FROM croffle.events e \
    CROSS JOIN LATERAL ( \
        SELECT t.cursor FROM croffle.events t \
        WHERE t.session_id = e.session_id AND t.bot_id = e.bot_id \
            AND t.kind = 'ai_started' AND t.cursor < e.cursor \
        ORDER BY t.cursor DESC LIMIT 1 \
    ) t \
    CROSS JOIN LATERAL ( \
        SELECT p.cursor, p.kind, CASE WHEN p.kind IN ('ai_boundary', 'ai_steered') \
            THEN p.text ELSE '' END AS text \
        FROM croffle.events p \
        WHERE p.session_id = e.session_id AND p.bot_id = e.bot_id \
            AND p.cursor > t.cursor AND p.cursor < e.cursor AND ",
    reply::splitting!("p"),
    " ORDER BY p.cursor \
    ) p \
    WHERE e.cursor = ANY ($1) AND e.kind = 'assistant' \
    ORDER BY e.cursor, p.cursor"
);

/// The stored parts that hold the start of the last message with words of
/// each split reply, and how much of the reply is before each, for the splits
/// `(reply, marked, at)` in `$1`, `$2`, and `$3`: a reply's text comes after
/// its last marker, at `marked`. No part without that start is sent, and none
/// for a reply with words only before its first split.
///
/// Offsets count UTF-16 units: a character outside the BMP is two.
const LAST: &str = "\
    WITH split AS ( \
        SELECT * FROM unnest($1::bigint[], $2::bigint[], $3::bigint[]) AS s (reply, marked, at) \
    ), part AS ( \
        SELECT r.reply, p.cursor, p.text, p.units, p.said, \
            sum(p.units) OVER (PARTITION BY r.reply ORDER BY p.cursor) AS until \
        FROM (SELECT DISTINCT reply, marked FROM split) r \
        JOIN croffle.events e ON e.cursor = r.reply \
        CROSS JOIN LATERAL ( \
            SELECT p.cursor, p.text, n.units, \
                n.units - char_length(p.text) + char_length(rtrim(p.text, E' \\t\\r\\n')) AS said \
            FROM croffle.events p \
            CROSS JOIN LATERAL ( \
                SELECT char_length(p.text) + char_length(regexp_replace( \
                    p.text, '[^\\U00010000-\\U0010FFFF]+', '', 'g')) AS units \
            ) n \
            WHERE p.session_id = e.session_id AND p.bot_id = e.bot_id \
                AND p.cursor > r.marked AND p.cursor <= e.cursor \
                AND p.kind IN ('assistant_part', 'assistant') \
            ORDER BY p.cursor \
        ) p \
    ), last AS ( \
        SELECT s.reply, max(s.at) AS at \
        FROM split s \
        JOIN ( \
            SELECT reply, max(until - units + said) AS said FROM part WHERE said > 0 GROUP BY reply \
        ) w ON w.reply = s.reply AND s.at < w.said \
        GROUP BY s.reply \
    ) \
    SELECT p.reply, p.until - p.units AS skipped, p.text \
    FROM part p JOIN last l ON l.reply = p.reply \
    WHERE p.until > l.at AND p.until - p.units < l.at + 2 * $4 \
    ORDER BY p.reply, p.cursor";

/// The latest message of a chat.
#[derive(Serialize)]
pub struct Message {
    cursor: i64,
    kind: String,
    bot_id: i64,
    actor_id: i64,
    created_at_ms: i64,
    /// Its start on one line, at most [`MAX_CHARS`] characters; empty only
    /// with images or files.
    text: String,
    /// How many images it has, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    image_count: Option<i32>,
    /// How many files it has, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    file_count: Option<i32>,
}

/// The latest post of a chat with friends, without withholding anything: every
/// copy has the same text, and a command there is only text.
#[derive(Serialize, sqlx::FromRow)]
pub struct Post {
    #[serde(skip)]
    chat: i64,
    #[serde(skip)]
    clipped: bool,
    cursor: i64,
    author: String,
    /// Zero for the person.
    author_bot: i64,
    text: String,
    /// Zero is unknown.
    at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    image_count: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    file_count: Option<i32>,
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum Last {
    Message(Message),
    Post(Post),
}

#[derive(sqlx::FromRow)]
struct Row {
    chat: i64,
    lead: i64,
    members: Vec<i64>,
    cursor: i64,
    kind: String,
    bot_id: i64,
    actor_id: i64,
    created_at_ms: i64,
    text: String,
    clipped: bool,
    image_count: Option<i32>,
    file_count: Option<i32>,
}

/// Sets the latest message of each of `chats`, which are in order of ID and
/// were read in `tx`.
pub(super) async fn fill(
    tx: &mut Transaction<'_, Postgres>,
    chats: &mut [Chat],
    friends: bool,
) -> Result<(), Fault> {
    let mut messages = load(tx, None, i64::MAX, friends).await?;
    for chat in chats {
        chat.last_message = messages.remove(&chat.id);
    }
    Ok(())
}

/// The latest message of the requested chats (all when `ids` is absent)
/// through `through`, with exactly the tree's command redaction, split-reply
/// and attachment conventions, and with `friends` also of those with friends.
pub async fn load(
    tx: &mut Transaction<'_, Postgres>,
    ids: Option<&[i64]>,
    through: i64,
    friends: bool,
) -> Result<HashMap<i64, Last>, Fault> {
    let rows: Vec<Row> = sqlx::query_as(LATEST)
        .bind(READ_CHARS)
        .bind(ids)
        .bind(through)
        .fetch_all(&mut **tx)
        .await?;
    let mentioned = |row: &Row| row.kind == "user" && room::mentions(&row.text);
    let names: HashMap<i64, String> = if rows.iter().any(mentioned) {
        sqlx::query_as::<_, (i64, String)>("SELECT id, name FROM croffle.bots")
            .fetch_all(&mut **tx)
            .await?
            .into_iter()
            .collect()
    } else {
        HashMap::new()
    };
    let split = split(tx, &rows).await?;
    let mut messages = HashMap::with_capacity(rows.len());
    for row in rows {
        let (shown, clipped) = if row.kind == "user" {
            let shown = without_arguments(&row.text, row.lead, &row.members, &names);
            (shown, row.clipped && shown.len() == row.text.len())
        } else if let Some(text) = split
            .get(&row.cursor)
            .map(Reply::text)
            .filter(|text| !text.is_empty())
        {
            (text, false)
        } else {
            (row.text.as_str(), row.clipped)
        };
        let text = preview(shown, clipped);
        if !text.is_empty() || row.image_count.is_some() || row.file_count.is_some() {
            messages.insert(
                row.chat,
                Last::Message(Message {
                    cursor: row.cursor,
                    kind: row.kind,
                    bot_id: row.bot_id,
                    actor_id: row.actor_id,
                    created_at_ms: row.created_at_ms,
                    text,
                    image_count: row.image_count,
                    file_count: row.file_count,
                }),
            );
        }
    }
    if friends {
        let posts: Vec<Post> = sqlx::query_as(POSTS)
            .bind(READ_CHARS)
            .bind(ids)
            .bind(through)
            .fetch_all(&mut **tx)
            .await?;
        messages.extend(posts.into_iter().map(|mut post| {
            post.text = preview(&post.text, post.clipped);
            (post.chat, Last::Post(post))
        }));
    }
    Ok(messages)
}

/// The replies among `rows` that the app shows as several messages, by cursor,
/// each with the start of its last one; without text where the words are all
/// in its first, which its row has.
async fn split(
    tx: &mut Transaction<'_, Postgres>,
    rows: &[Row],
) -> Result<HashMap<i64, Reply>, Fault> {
    let replies: Vec<i64> = rows
        .iter()
        .filter(|row| row.kind == "assistant" && row.image_count.is_none())
        .map(|row| row.cursor)
        .collect();
    let mut split: HashMap<i64, Reply> = HashMap::new();
    if replies.is_empty() {
        return Ok(split);
    }
    // Where the markers of each reply end.
    let mut marked: HashMap<i64, i64> = HashMap::new();
    let mut markers = sqlx::query(MARKERS).bind(replies).fetch(&mut **tx);
    while let Some(row) = markers.try_next().await? {
        let reply = row.try_get("reply")?;
        split
            .entry(reply)
            .or_default()
            .event(row.try_get("kind")?, row.try_get("text")?);
        marked.insert(reply, row.try_get("cursor")?);
    }
    drop(markers);
    let (mut of, mut after, mut at) = (Vec::new(), Vec::new(), Vec::new());
    for (cursor, reply) in &split {
        for offset in reply.splits().filter_map(|at| i64::try_from(at).ok()) {
            of.push(*cursor);
            after.push(marked[cursor]);
            at.push(offset);
        }
    }
    if of.is_empty() {
        return Ok(split);
    }
    let mut parts = sqlx::query(LAST)
        .bind(of)
        .bind(after)
        .bind(at)
        .bind(READ_CHARS)
        .fetch(&mut **tx);
    while let Some(row) = parts.try_next().await? {
        let skipped: i64 = row.try_get("skipped")?;
        if let Some(reply) = split.get_mut(&row.try_get("reply")?)
            && let Ok(skipped) = usize::try_from(skipped)
        {
            reply.skip_to(skipped);
            reply.event("assistant", row.try_get("text")?);
        }
    }
    Ok(split)
}

/// The user's `text` in a chat of `lead` and, in a group, `members`, up to
/// the verb and node when user routing treats it as a node action. Direct-chat
/// references to other bots remain prose, as do inline and punctuation-ended
/// mentions. `names` are those of the bots; command arguments are never scanned.
fn without_arguments<'a>(
    text: &'a str,
    lead: i64,
    members: &[i64],
    names: &HashMap<i64, String>,
) -> &'a str {
    let command = if room::mentions(text) {
        let names = names.iter().map(|(id, name)| (*id, name.as_str()));
        room::Roster::new(lead, members, names)
            .user_addressed(text)
            .map_or(text, |(_, command)| command)
    } else {
        text
    };
    if risk::parse_node(command).is_none() {
        return text;
    }
    let command = command.trim_start();
    let verb = command.find(char::is_whitespace).unwrap_or(command.len());
    &text[..text.len() - command.len() + verb]
}

/// Render one raw source once, before the visible cut. Complete malformed
/// forms remain literal; only an actually clipped source drops its tail.
fn preview(text: &str, clipped: bool) -> String {
    let end = text
        .char_indices()
        .nth(READ_CHARS as usize)
        .map_or(text.len(), |(at, _)| at);
    let shown = if clipped || end < text.len() {
        chat_links::prefix(&text[..end])
    } else {
        chat_links::titles(text)
    };
    one_line(&shown, MAX_CHARS)
}

/// The first `limit` characters of `text`, each run of whitespace and
/// control characters read as one space, without any at either end.
pub fn one_line(text: &str, limit: usize) -> String {
    let words = text
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty());
    let mut line: String = words
        .enumerate()
        .flat_map(|(n, word)| (n > 0).then_some(' ').into_iter().chain(word.chars()))
        .take(limit)
        .collect();
    line.truncate(line.trim_end().len());
    line
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Database;

    /// The list opens as fast whatever a chat with friends holds.
    #[tokio::test]
    async fn the_list_reads_little_of_a_room_with_many_posts() {
        let db = Database::create().await;
        let chat = posts::testing::fill(&db.pool, 30_000).await;
        let mut tx = posts::testing::guarded(&db.pool).await;
        let latest: Vec<String> = sqlx::query_scalar(posts::testing::explain(POSTS))
            .bind(READ_CHARS)
            .bind(None::<&[i64]>)
            .bind(i64::MAX)
            .fetch_all(&mut *tx)
            .await
            .expect("plan");
        posts::testing::assert_quick(&latest, &["events_room_seq"], 0);
        let friends = posts::testing::explain(crate::chat::tree::FRIENDS);
        let list: Vec<String> = sqlx::query_scalar(friends)
            .fetch_all(&mut *tx)
            .await
            .expect("plan");
        posts::testing::assert_quick(&list, &["events_room_seq"], 0);
        let found = load(&mut tx, None, i64::MAX, true).await.expect("list");
        let Some(Last::Post(post)) = found.get(&chat) else {
            panic!("the newest post")
        };
        assert_eq!(post.text, "Post number 30000");
        drop(tx);
        db.drop().await;
    }

    #[test]
    fn previews_decode_once_before_cutting_and_keep_complete_invalid_forms() {
        let raw = format!("{}#[42:제목%40봇%23] tail", "가".repeat(MAX_CHARS - 3));
        assert_eq!(
            preview(&raw, false),
            format!("{}#제목", "가".repeat(MAX_CHARS - 3))
        );
        assert_eq!(preview("#[1:%23%5B2:literal%5D]", false), "##[2:literal]");
        assert_eq!(preview("앞 #[42:unfinished", false), "앞 #[42:unfinished");
        assert_eq!(preview("앞 #[42:unfinished", true), "앞");
        assert_eq!(preview("#[42:a\nb] #[01:no]", false), "#[42:a b] #[01:no]");
        let raw = "#[9223372036854775807:%40]".repeat(MAX_CHARS);
        assert_eq!(preview(&raw, false), "#@".repeat(MAX_CHARS / 2));
        assert_eq!(one_line("#[42:plain]", MAX_CHARS), "#[42:plain]");
    }

    #[test]
    fn a_line_is_cut_by_characters_and_never_blank_at_its_ends() {
        let line = |text: &str| one_line(text, MAX_CHARS);
        assert_eq!(line(" \n a\t\u{0}b\u{3000}\r\nc "), "a b c");
        assert_eq!(line(" \n\u{3000}"), "");
        assert_eq!(
            line(&"\u{1F600}".repeat(MAX_CHARS + 1)),
            "\u{1F600}".repeat(MAX_CHARS)
        );
        let word = "가".repeat(MAX_CHARS - 1);
        assert_eq!(line(&format!("{word} 나")), word);
    }

    #[test]
    fn only_routed_node_actions_lose_what_follows_the_verb() {
        let names = HashMap::from([(1, "Al".to_owned()), (2, "Al Bo".to_owned())]);
        let (direct, group): (&[i64], &[i64]) = (&[], &[1, 2]);
        for (text, members, shown) in [
            ("/run ls -la", direct, "/run"),
            ("/run echo #[42:private%40bot]", direct, "/run"),
            (" /write@3 a/b\ncontents", direct, " /write@3"),
            ("/read\u{3000}notes.txt", direct, "/read"),
            ("/computer {\"action\":\"x\"}", direct, "/computer"),
            ("@Al Bo /run ls", group, "@Al Bo /run"),
            ("@#2\n/write p\nq", group, "@#2\n/write"),
            ("@Al @#2 /run echo @Unknown", group, "@Al @#2 /run"),
            ("@Al /run echo @#2", direct, "@Al /run"),
            ("@#1 /read private", direct, "@#1 /read"),
            ("/run ls", group, "/run"),
            // Plain chat stays whole.
            ("/computer says no", direct, "/computer says no"),
            ("/say slack hi", direct, "/say slack hi"),
            ("why /run ls?", direct, "why /run ls?"),
            ("@Al why /run ls?", group, "@Al why /run ls?"),
            ("@Al /run ls", direct, "@Al /run"),
            ("@Al Bo /run ls", direct, "@Al Bo /run ls"),
            ("@#2 /read private", direct, "@#2 /read private"),
            ("@Al @Al Bo /run ls", direct, "@Al @Al Bo /run ls"),
            ("@Al, /run ls", group, "@Al, /run ls"),
            ("@Al! /run ls", direct, "@Al! /run ls"),
            ("please @Al /run ls", group, "please @Al /run ls"),
            ("@Zed /run ls", direct, "@Zed /run ls"),
        ] {
            assert_eq!(
                without_arguments(text, 1, members, &names),
                shown,
                "{text:?}"
            );
        }
    }
}
