//! What the parts of a chat share about its log and its turns.

use croffle_proto::{MAX_CHAT_TEXT_BYTES, v1};
use sqlx::{PgExecutor, Postgres, Transaction};

use crate::Fault;
use crate::db::PgPool;
pub use crate::private_chat;

pub const MAX_NAME_CHARS: usize = 64;
/// The `ai_failed` code [`recover`] stores for a turn that the engine
/// stopped in the middle of (restart, reload, crash, or stop), as opposed
/// to a [`Fault`] of the turn itself.
pub const INTERRUPTED: &str = "interrupted";
/// The same when it has files, alone or beside images.
pub const FILES_ONLY: &str = "Summarize what is attached to this message.";
/// What the AI is asked when a message is images without text.
pub const IMAGES_ONLY: &str = "Describe the attached images.";

/// `Ok` while `turn` is a running turn of `session` (its `ai_turn` or one
/// of its `parallel_turns`), the session's batch is not cancelled, and its
/// lease is live; run by `bot`: the one its `ai_started` event names, the
/// chat's own bot, a member, or a guest the message named, so no other bot
/// acts in it, also while siblings of the batch run. `Conflict` otherwise.
/// Inside a transaction the session row
/// stays share-locked, so a cancellation commits either before the check or
/// after the writes.
pub async fn turn_runs<'e>(
    db: impl PgExecutor<'e>,
    session: i64,
    bot: i64,
    turn: i64,
) -> Result<(), Fault> {
    sqlx::query_scalar::<_, i32>(
        "SELECT 1 FROM croffle.sessions s \
         WHERE s.id = $1 AND (s.ai_turn = $3 OR $3 = ANY (s.parallel_turns)) \
           AND NOT s.cancel_requested AND s.lease_expires > now() \
           AND EXISTS (SELECT 1 FROM croffle.events t \
               WHERE t.cursor = $3 AND t.session_id = s.id AND t.kind = 'ai_started' \
                 AND t.bot_id = $2) \
         FOR SHARE OF s",
    )
    .bind(session)
    .bind(bot)
    .bind(turn)
    .fetch_optional(db)
    .await?
    .map(drop)
    .ok_or(Fault::Conflict)
}

/// The version and text of the notes of the chat `session`: version 0 in one
/// that never had any.
pub async fn notes(pool: &PgPool, session: i64) -> Result<(i64, String), Fault> {
    let notes = sqlx::query_as("SELECT notes_version, notes FROM croffle.sessions WHERE id = $1")
        .bind(session)
        .fetch_optional(pool)
        .await?;
    Ok(notes.unwrap_or_default())
}

/// `text` cut into event texts of at most [`MAX_CHAT_TEXT_BYTES`], each
/// after its last whitespace where there is one, so that no cut splits a
/// word.
pub fn chunks(mut text: &str) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        if text.is_empty() {
            return None;
        }
        let mut end = text.floor_char_boundary(MAX_CHAT_TEXT_BYTES);
        if end < text.len()
            && let Some((at, space)) = text[..end]
                .char_indices()
                .rev()
                .find(|(_, c)| c.is_whitespace())
        {
            end = at + space.len_utf8();
        }
        let (chunk, rest) = text.split_at(end);
        text = rest;
        Some(chunk)
    })
}

pub fn event(kind: &str, bot_id: i64, session_id: i64, approval_id: i64, text: &str) -> v1::Event {
    v1::Event {
        kind: kind.to_owned(),
        bot_id,
        session_id,
        approval_id,
        text: text.to_owned(),
        ..v1::Event::default()
    }
}

/// Retrieve the initiating message even if the provider lost its thread.
/// A queued turn names the exact earlier message, not necessarily the last
/// one before the turn; so does a group member's follow-up, whose message
/// carries the first member's `bot_id`. Automatic turns have no initiating
/// user message, and one of images alone has no text to retrieve.
pub async fn original_request(
    tx: &mut Transaction<'_, Postgres>,
    session: i64,
    turn: i64,
) -> Result<Option<String>, Fault> {
    let text: Option<String> = sqlx::query_scalar(
        "SELECT u.text FROM croffle.events t JOIN croffle.events u \
             ON u.session_id = t.session_id AND u.actor_id = t.actor_id \
         WHERE t.session_id = $1 AND t.cursor = $2 AND t.kind = 'ai_started' \
           AND u.kind = 'user' AND u.cursor < t.cursor \
           AND (t.text = '' OR t.text = u.cursor::text) \
         ORDER BY u.cursor DESC LIMIT 1",
    )
    .bind(session)
    .bind(turn)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(text.filter(|text| !text.is_empty()))
}

/// Whether `prompt` stands in for the text of a message without any.
pub fn wordless(prompt: &str) -> bool {
    matches!(prompt, IMAGES_ONLY | FILES_ONLY)
}

/// The same one-line name at creation and on a later profile change.
pub fn bot_name(name: &str) -> Result<&str, Fault> {
    let name = name.trim();
    if !(1..=MAX_NAME_CHARS).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return Err(Fault::Invalid);
    }
    Ok(name)
}

/// Whose content may go to other chats: what the user and the bot said to
/// each other alone, never what a connected app or a channel wrote. What a
/// turn may do does not depend on it.
/// `s` is the session row. `direct` is the same for the session row `$chat`,
/// archived or not.
#[macro_export]
macro_rules! private_chat {
    (scope) => {
        concat!(
            $crate::private_chat!(direct "s"),
            " AND NOT s.archived AND NOT EXISTS (\
                 SELECT 1 FROM croffle.archived_chat_folders f WHERE f.id = s.folder_id)"
        )
    };
    (direct $chat:literal) => {
        concat!(
            $chat,
            ".members = '{}' AND NOT ",
            $chat,
            ".channel_only AND NOT ",
            $chat,
            ".connected_app AND NOT EXISTS (\
                 SELECT 1 FROM croffle.connect_grants g WHERE g.session_id = ",
            $chat,
            ".id)"
        )
    };
    // $1 bots, $2 session, as in /history. An import is an ordered prefix
    // of the chat, not a series of AI turns. Each final cursor names one
    // message, even for consecutive messages from the same speaker.
    (imports) => {
        "SELECT a.cursor AS id, a.bot_id AS bot, a.image_count AS images, \
                CASE a.kind WHEN 'import_user' THEN 'user' ELSE 'assistant' END AS role, \
                COALESCE(( \
                    SELECT string_agg(p.text, '' ORDER BY p.cursor) FROM croffle.events p \
                    WHERE p.session_id = a.session_id AND p.bot_id = a.bot_id \
                      AND p.kind = a.kind || '_part' AND p.cursor < a.cursor \
                      AND p.cursor > COALESCE(( \
                          SELECT e.cursor FROM croffle.events e \
                          WHERE e.session_id = a.session_id AND e.bot_id = a.bot_id \
                            AND e.kind IN ('import_user', 'import_assistant') \
                            AND e.cursor < a.cursor ORDER BY e.cursor DESC LIMIT 1 \
                      ), 0) \
                ), '') || a.text AS text \
         FROM croffle.sessions s JOIN croffle.events a \
           ON a.session_id = s.id AND a.bot_id = s.bot_id \
         WHERE s.id = $2 AND s.bot_id = ANY ($1) AND a.cursor < s.ai_turn \
           AND a.kind IN ('import_user', 'import_assistant') AND s.members = '{}'"
    };
}
