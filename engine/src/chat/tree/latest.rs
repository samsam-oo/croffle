//! The latest message of each listed chat, as `GET /api/chat/tree` shows it:
//! the newest user or assistant message (live or imported) that says or
//! shows anything.
//!
//! A reply stored in several events (`assistant_part`, then `assistant`) is
//! one message: it has the cursor, sender, and time of its `assistant` event
//! and the start of the whole reply as text. A typed node action is cut right
//! after its verb and node, so that what was typed for a node stays out of
//! the list; leading mentions stay. Images the AI shows count as a
//! message of kind `assistant` with their caption, if any, as text; the end
//! of their reply takes over only if the reply has text.

use std::collections::HashMap;

use serde::Serialize;
use sqlx::{Postgres, Transaction};

use super::Chat;
use crate::chat::room;
use crate::{Fault, risk};

/// Longest `text` of a message in the list, in characters.
const MAX_CHARS: usize = 120;
/// Characters read of a message, leading whitespace aside: more than are
/// shown, since runs of whitespace become one space.
const READ_CHARS: i32 = 480;

/// The latest message of every listed chat that has one, by chat, with its
/// first `$1` characters. A `user` message that may be a node action comes
/// whole: only that tells whether it is one.
///
/// All lookups go by `events_session_cursor`. The events of one message are
/// stored together: walk back over only its matching `_part` events.
const LATEST: &str = "\
    SELECT s.id AS chat, m.cursor, m.kind, m.bot_id, m.actor_id, m.created_at_ms, m.text, \
        m.image_count \
    FROM croffle.sessions s \
    CROSS JOIN LATERAL ( \
        SELECT e.cursor, CASE WHEN e.kind IN ('user', 'import_user') THEN 'user' \
            ELSE 'assistant' END AS kind, \
            e.bot_id, e.actor_id, e.created_at_ms, nullif(e.image_count, 0) AS image_count, \
            CASE WHEN e.kind = 'user' AND e.text ~ '/(run|read|write|computer)' THEN e.text \
                ELSE coalesce(head.text, '') END AS text \
        FROM croffle.events e \
        LEFT JOIN LATERAL ( \
            SELECT left(ltrim(p.text, E' \\t\\r\\n'), $1) AS text \
            FROM croffle.events p \
            WHERE p.session_id = s.id AND p.cursor <= e.cursor \
                AND p.cursor > coalesce(( \
                    SELECT b.cursor FROM croffle.events b \
                    WHERE b.session_id = s.id AND b.cursor < e.cursor \
                        AND NOT (b.kind = e.kind || '_part' AND b.bot_id = e.bot_id) \
                    ORDER BY b.cursor DESC LIMIT 1 \
                ), 0) \
                AND ltrim(p.text, E' \\t\\r\\n') <> '' \
            ORDER BY p.cursor LIMIT 1 \
        ) head ON true \
        WHERE e.session_id = s.id AND e.kind IN ('user', 'assistant', 'assistant_images', \
            'import_user', 'import_assistant') \
            AND (head.text IS NOT NULL OR e.image_count > 0) \
        ORDER BY e.cursor DESC LIMIT 1 \
    ) m \
    WHERE NOT s.channel_only ORDER BY s.id";

/// The latest message of a chat.
#[derive(Serialize)]
pub(super) struct Message {
    cursor: i64,
    kind: String,
    bot_id: i64,
    actor_id: i64,
    created_at_ms: i64,
    /// Its start on one line, at most [`MAX_CHARS`] characters; empty only
    /// with images.
    text: String,
    /// How many images it has, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    image_count: Option<i32>,
}

#[derive(sqlx::FromRow)]
struct Row {
    chat: i64,
    cursor: i64,
    kind: String,
    bot_id: i64,
    actor_id: i64,
    created_at_ms: i64,
    text: String,
    image_count: Option<i32>,
}

/// Sets the latest message of each of `chats`, which are in order of ID and
/// were read in `tx`.
pub(super) async fn fill(
    tx: &mut Transaction<'_, Postgres>,
    chats: &mut [Chat],
) -> Result<(), Fault> {
    let rows: Vec<Row> = sqlx::query_as(LATEST)
        .bind(READ_CHARS)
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
    let mut rows = rows.into_iter().peekable();
    for chat in chats {
        let Some(row) = rows.next_if(|row| row.chat == chat.id) else {
            continue;
        };
        let shown = if row.kind == "user" {
            without_arguments(&row.text, chat.bot_id, &chat.members, &names)
        } else {
            row.text.as_str()
        };
        let text = one_line(shown, MAX_CHARS);
        if !text.is_empty() || row.image_count.is_some() {
            chat.last_message = Some(Message {
                cursor: row.cursor,
                kind: row.kind,
                bot_id: row.bot_id,
                actor_id: row.actor_id,
                created_at_ms: row.created_at_ms,
                text,
                image_count: row.image_count,
            });
        }
    }
    Ok(())
}

/// The user's `text` in a chat of `lead` and, in a group, `members`, up to
/// the verb and node when it is a node action; `names` are those of the bots.
fn without_arguments<'a>(
    text: &'a str,
    lead: i64,
    members: &[i64],
    names: &HashMap<i64, String>,
) -> &'a str {
    let command = if room::mentions(text) {
        let names = names.iter().map(|(id, name)| (*id, name.as_str()));
        room::Roster::new(lead, members, names)
            .addressed(text)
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

/// The first `limit` characters of `text`, each run of whitespace and
/// control characters read as one space, without any at either end.
pub(super) fn one_line(text: &str, limit: usize) -> String {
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
    fn only_node_actions_lose_what_follows_the_verb() {
        let names = HashMap::from([(1, "Al".to_owned()), (2, "Al Bo".to_owned())]);
        let (direct, group): (&[i64], &[i64]) = (&[], &[1, 2]);
        for (text, members, shown) in [
            ("/run ls -la", direct, "/run"),
            (" /write@3 a/b\ncontents", direct, " /write@3"),
            ("/read\u{3000}notes.txt", direct, "/read"),
            ("/computer {\"action\":\"x\"}", direct, "/computer"),
            ("@Al Bo /run ls", group, "@Al Bo /run"),
            ("@#2\n/write p\nq", group, "@#2\n/write"),
            ("/run ls", group, "/run"),
            // Plain chat stays whole.
            ("/computer says no", direct, "/computer says no"),
            ("/say slack hi", direct, "/say slack hi"),
            ("why /run ls?", direct, "why /run ls?"),
            ("@Al why /run ls?", group, "@Al why /run ls?"),
            ("@Al /run ls", direct, "@Al /run"),
            ("@Al Bo /run ls", direct, "@Al Bo /run"),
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
