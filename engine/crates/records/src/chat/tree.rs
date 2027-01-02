//! The chat list: one order for all devices of an account.
//!
//! Each private chat is one session. A direct chat talks to one bot
//! (`bot_id`, empty `members`); each bot has one primary direct chat, the
//! one `GET /api/bots` lists, and may have any number of others.
//! A group chat has 2 to 64 member bots, `bot_id` being
//! its lead. Chats with the same members are independent of each other. The
//! kind and bots of a chat never change.
//!
//! Shared rooms (`room`) stand alongside private chats (`chat`) and folders
//! at every level. Their order and folder are private to this account.
//! Changing either leaves the shared conversation untouched.
//!
//! Folders hold any chats and nest up to eight deep. Each nested folder
//! includes its `parent_id` in the response; roots omit it.
//! `closed` is whether the user closed the folder, on whichever device; it
//! hides nothing.
//! `archived` marks only the item itself: clients hide what lies in an
//! archived folder, and an archived chat stays usable. Nothing is deleted.
//! `hidden` marks a chat that goes on out of the list (module
//! [`super::hidden`]); it is never archived as well: the later of the two
//! changes counts. Its folder, pin and place in the order stay, but shown
//! again it leaves an archived folder for the root.
//! A schedule that runs in an archived chat brings it back ([`unarchive`]), and
//! leaves a hidden one hidden. One that
//! opens a chat for each run ([`scheduled_chat`]) leaves [`RESERVED_CHATS`]
//! places for the chats people make.
//!
//! A chat that only holds the conversation of a channel connection
//! (`sessions.channel_only`) is internal: it is in no list below, counts
//! towards no limit here, and is an unknown item to every change.
//!
//! An external app the user lets chat with a bot has one direct chat of its
//! own ([`connected_session`]), listed and changed like any other.
//!
//! A page that knows friend and group chats in the log gets each shared room
//! as one of the chats (module [`crate::events::posts`]), with `"room":"…"`, its ID,
//! `bot_id` 0 and no members. Its latest message is `{"cursor":n,
//! "author":"…","author_bot":n,"text":"…","at":n}`, and notes, edits and
//! reactions are no activity. It is moved, pinned, hidden, archived and
//! ordered as a chat, but its name is everyone's and changes in the room
//! (`people.rs`), and one that is over stays in the archive. Its folder
//! and its place in the order are kept with the room, so another page finds
//! them there.
//!
//! - `GET /api/chat/tree` answers `{"folders":[{"id":n,"title":"…",
//!   "archived":bool,"closed":bool}],"chats":[{"id":n,"bot_id":n,"members":[n],
//!   "title":"…","folder_id":n|null,"pinned":bool,"archived":bool,"hidden":bool,
//!   "activity":n,"last_message":{"cursor":n,"kind":"user"|"assistant",
//!   "bot_id":n,"actor_id":n,"created_at_ms":n,"text":"…","image_count":n,
//!   "file_count":n}}],
//!   "rooms":[{"id":n,"room_id":"…","folder_id":n}],
//!   "order":[{"kind":"chat"|"folder"|"room","id":n}],
//!   "auto_organize_undo_ids":[n]}`, folders
//!   and chats oldest first. `rooms` maps local order IDs to the room IDs
//!   of `/api/people`, excluding closed rooms and private worker copies.
//!   A room at the root omits `folder_id`; `rooms` is absent when empty.
//!   `activity` is the cursor of the chat's newest
//!   event other than its creation, notices, channel messages, and taking
//!   messages back, or 0, so an unused primary chat has 0. `connected`, only
//!   there when true, marks the chat of a connected app, and `fork`
//!   `{"chat_id":n,"cursor":n,"end":n}` a forked chat (module `fork`): the
//!   chat it was copied from, the message there after which it goes its own
//!   way, and the last copied event in it.
//!   `history`, only there in a chat with friends that had entries before the
//!   user came, is the cursor of the last of them. Like what a fork copied,
//!   they are in the chat's history alone.
//!   `last_message` is the newest message of the user or a bot, its `text`
//!   the start of it on one line, at most 120 characters, of a reply that
//!   steps split the start of its last message (module `latest`);
//!   it is absent in a chat without one. `image_count` and
//!   `file_count` are there only for a message with images or files, whose
//!   `text` may be empty.
//!   A chat still titled [`NEW_CHAT`] shows the start of its first `user`
//!   message with text instead, so the title follows that message without a
//!   write. Imported titles are always literal, even [`NEW_CHAT`].
//!   `auto_organize_undo_ids`, omitted when empty, lists unexpired automatic
//!   filing undo IDs newest first. Each can be passed to `undo_organize`;
//!   protected or changed results conflict without hiding older records.
//!   These records survive later automatic and manual Organize runs.
//!   `order` lists each chat, folder and room once, including nested and
//!   archived items: those not yet placed first, the newest leading, then
//!   the others as placed.
//! - `POST /api/chat/tree` takes one change and answers `{"id":n}`, the
//!   new or changed item:
//!   - `{"op":"chat","bot_id":n,"members":[n],"title":"…","folder_id":n|null}`
//!     creates a direct chat (`members` empty) or a group chat of `members`
//!     led by `bot_id`, one of them;
//!   - `{"op":"folder","title":"…"}` creates a folder;
//!   - `{"op":"rename","kind":"chat"|"folder","id":n,"title":"…"}`; renaming
//!     a chat, to any title, ends its [automatic title](#automatic-titles);
//!   - `{"op":"move","kind":"chat"|"folder"|"room","id":n,"folder_id":n|null}`
//!     moves an item into a folder or back to the root. `organize` never
//!     files rooms or private chats moved by hand;
//!   - `{"op":"reorder","kind":"chat"|"folder"|"room","id":n,
//!     "target_kind":"chat"|"folder"|"room","target_id":n,"after":bool}`
//!     places an item just after or before another one in `order` and keeps
//!     the whole order. It moves nothing into or out of a folder;
//!   - `{"op":"pin","id":n,"pinned":bool}` pins a chat;
//!   - `{"op":"archive","kind":"chat"|"folder","id":n,"archived":bool}`;
//!     archiving a hidden chat ends its hiding;
//!   - `{"op":"fold","id":n,"closed":bool}` closes or opens a folder;
//!   - `{"op":"hide","id":n,"hidden":bool}` hides a chat or shows it again;
//!     hiding an archived chat takes it out of the archive;
//!   - `{"op":"organize"}` files eligible private chats, including those
//!     previously filed automatically, and puts folders first at each level.
//!     It answers the undo ID, or 0 when it changed nothing;
//!     `{"op":"undo_organize","id":n}` undoes the latest manual Organize or
//!     an independent automatic filing within one hour (`tree::organize`).
//!
//!   Each change commits with a `chat_tree` event (bot, session, and
//!   approval 0, empty text) that tells devices to read the tree again.
//!   Titles are trimmed and must be 1 to [`MAX_TITLE_CHARS`] characters
//!   without control characters or credentials. An unknown item or bot, or
//!   an item placed by itself, is `invalid`; more than [`MAX_CHATS`] chats
//!   or [`MAX_FOLDERS`] folders is `limited`.
//!
//! Both routes need `Authorization: Bearer <key>` of an active device. A
//! body is JSON of at most [`MAX_TREE_BYTES`] with exactly the documented
//! fields; nullable fields are still required.
//!
//! # Automatic titles
//!
//! A chat, direct or group, created with the title [`NEW_CHAT`] is
//! marked `auto_title`. [`set_auto_title`] names a marked chat once; that,
//! or any rename, clears the mark, so a chat a person titled is never
//! renamed. Until then the chat shows the start of its first message as
//! above.

use std::borrow::Cow;

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use croffle_proto::v1;
use serde::{Deserialize, Deserializer, Serialize};
use sqlx::types::Json;
use sqlx::{PgExecutor, Postgres, Transaction};

use super::hidden;
use crate::events::posts;
use crate::http;
use crate::mcp::oauth;
use crate::services::Services;
use crate::text::{chat_links, invisible};
use crate::{Fault, api, events, guard};

pub mod latest;

/// The SQL expression of a chat's `activity`, the session being aliased
/// `s`: the cursor of its newest event other than those of creating it,
/// notices, reaction deltas, the state of background commands, and channel
/// messages, which no device sees, or 0. A macro so queries can `concat!` it.
#[macro_export]
macro_rules! activity {
    () => {
        "coalesce((SELECT max(e.cursor) FROM croffle.events e WHERE e.session_id = s.id \
         AND e.kind NOT IN ('bot', 'session', 'chat_tree', 'channel', \
             'notice', 'notice_sent', 'job_state', 'chat_rewound', 'chat_restored', 'chat_react')), 0)"
    };
    // Of a chat with friends: its newest message, also a deleted one, as
    // deleting moves no chat. It is found by `events_room_seq`: the greatest
    // cursor would be looked for among the posts of all chats.
    (posts) => {
        concat!(
            "coalesce((SELECT e.cursor FROM croffle.event_records e \
             WHERE e.session_id = s.id AND e.room_seq > 0 AND e.hidden_by = 0 AND ",
            $crate::events::posts::shown!("e"),
            " ORDER BY e.room_seq DESC LIMIT 1), 0)"
        )
    };
}
pub use crate::activity;

/// The SQL expression of a chat's displayed title, the session being
/// aliased `s`: its own, or for one titled `$1` ([`NEW_CHAT`]) the first
/// `$2` characters of its first `user` message with text, if any, on one
/// line. A possible chat link instead returns a longer bounded raw sample:
/// consumers call [`display_title`] once for a derived title, never for a
/// saved title. SQL never decodes links. The raw bound is
/// `120 * 13 + chat_links::MAX_TOKEN_CHARS + 1` characters.
/// An import at the start keeps its explicit title even when a user later
/// continues the chat. Reads that message by `events_session_cursor`.
#[macro_export]
macro_rules! displayed_title {
    () => {
        "CASE WHEN s.title = $1 THEN coalesce(( \
            SELECT CASE WHEN e.kind = 'user' THEN nullif(CASE \
                WHEN strpos(left(line.text, $2), '#[') > 0 THEN \
                    left(raw.text, 1944) \
                ELSE btrim(left(line.text, $2)) END, '') END \
            FROM croffle.events e \
            CROSS JOIN LATERAL (SELECT btrim(regexp_replace( \
                e.text, '[[:space:][:cntrl:]]+', ' ', 'g')) AS text) line \
            CROSS JOIN LATERAL (SELECT regexp_replace( \
                e.text, '^[[:space:][:cntrl:]]+', '') AS text) raw \
            WHERE e.session_id = s.id AND ((e.kind = 'user' AND e.text <> '') \
                OR e.kind IN ('import_user', 'import_assistant')) \
            ORDER BY e.cursor LIMIT 1 \
        ), s.title) ELSE s.title END"
    };
}
pub use crate::displayed_title;

/// Title of a new chat until it is named automatically or by a person;
/// shown as the start of its first message meanwhile.
pub const NEW_CHAT: &str = "New chat";
/// Longest chat or folder title, in characters.
pub const MAX_TITLE_CHARS: usize = 80;

/// Finishes a derived first-message [`displayed_title!`] sample once.
/// Callers keep saved/imported titles literal. Ordinary SQL titles without
/// possible links retain the caller's existing character limit.
/// A canonical 19-digit ID and one escaped label character use at most
/// 13 raw characters per displayed character. The SQL sample covers even
/// callers requesting 120 characters, plus a token and a clipping sentinel.
pub fn display_title(title: &str) -> Cow<'_, str> {
    if !title.contains("#[") && title.chars().take(121).count() <= 120 {
        return Cow::Borrowed(title);
    }
    const READ_CHARS: usize = 120 * 13 + chat_links::MAX_TOKEN_CHARS;
    let shown = if let Some((end, _)) = title.char_indices().nth(READ_CHARS) {
        chat_links::prefix(&title[..end])
    } else {
        chat_links::titles(title)
    };
    Cow::Owned(latest::one_line(&shown, MAX_TITLE_CHARS))
}
/// Fewest bots in a group chat.
pub const MIN_MEMBERS: usize = 2;
/// Most bots in a group chat.
pub const MAX_MEMBERS: usize = 64;
/// Most chats one engine lists.
pub const MAX_CHATS: i64 = 4096;
/// Places in [`MAX_CHATS`] that scheduled runs never take. Chats are not
/// deleted, so a frequent schedule would otherwise use up all of them.
pub const RESERVED_CHATS: i64 = 1024;
/// Most folders one engine holds.
pub const MAX_FOLDERS: i64 = 1024;

/// Advisory lock key of tree changes: checks and the change they allow
/// commit together, one change at a time.
const TREE_LOCK: i64 = i64::from_be_bytes(*b"crofltre");

/// Every listed chat with its activity and displayed title, by
/// `events_session_cursor` for both per-chat lookups.
const CHATS: &str = concat!(
    "SELECT s.id, s.bot_id, s.members, ",
    displayed_title!(),
    " AS title, s.title = $1 AS derived_title, s.folder_id, s.pinned, s.archived, s.hidden, ",
    activity!(),
    " AS activity, s.connected_app OR EXISTS ( \
            SELECT 1 FROM croffle.connect_grants g WHERE g.session_id = s.id) AS connected, \
         CASE WHEN s.fork_of IS NOT NULL THEN jsonb_build_object( \
             'chat_id', s.fork_of, 'cursor', s.fork_at, 'end', s.fork_end) END AS fork \
     FROM croffle.sessions s WHERE NOT s.channel_only ORDER BY s.id",
);

/// [`CHATS`] for the chats with friends.
const FRIENDS: &str = concat!(
    "SELECT s.id, 0::bigint AS bot_id, s.members, s.title, s.folder_id, s.pinned, s.archived, \
         s.hidden, ",
    activity!(posts),
    " AS activity, false AS connected, NULL::jsonb AS fork, s.room, \
         CASE WHEN s.history_end > 0 THEN (SELECT e.cursor FROM croffle.event_records e \
             WHERE e.session_id = s.id AND e.room_seq > 0 AND e.room_seq <= s.history_end \
             ORDER BY e.room_seq DESC LIMIT 1) END AS history \
     FROM croffle.chat_sessions s WHERE s.room IS NOT NULL AND NOT s.channel_only",
);

const FOLDERS: &str =
    "SELECT id, title, archived, closed, parent_id FROM croffle.chat_folders ORDER BY id";

/// With `$1`, only the rooms that are none of [`FRIENDS`].
const ROOMS: &str = "\
    SELECT r.roster_id AS id, r.id AS room_id, r.folder_id FROM croffle.roster_rooms r \
    WHERE NOT $1 OR NOT EXISTS (SELECT 1 FROM croffle.chat_sessions s WHERE s.room = r.id) \
    ORDER BY r.roster_id";

/// Every listed item once: those missing in `chat_order`, the newest first,
/// then the others in their order. Kinds are the discriminants of [`Item`].
/// With `$1`, chats with friends are chats, whose place is that of the room.
const ORDER: &str = "\
    SELECT kind, id FROM ( \
        SELECT o.position, s.created_at, 0 AS kind, s.id \
        FROM croffle.sessions s LEFT JOIN croffle.chat_order o ON o.chat_id = s.id \
        WHERE NOT s.channel_only \
        UNION ALL \
        SELECT o.position, s.created_at, 0, s.id \
        FROM croffle.chat_sessions s JOIN croffle.people_rooms r ON r.id = s.room \
        LEFT JOIN croffle.chat_order o ON o.room_id = r.roster_id \
        WHERE $1 AND NOT s.channel_only \
        UNION ALL \
        SELECT o.position, f.created_at, 1, f.id \
        FROM croffle.chat_folders f LEFT JOIN croffle.chat_order o ON o.folder_id = f.id \
        UNION ALL \
        SELECT o.position, r.created_at, 2, r.roster_id \
        FROM croffle.roster_rooms r LEFT JOIN croffle.chat_order o ON o.room_id = r.roster_id \
        WHERE NOT $1 OR NOT EXISTS (SELECT 1 FROM croffle.chat_sessions s WHERE s.room = r.id) \
    ) items ORDER BY position NULLS FIRST, created_at DESC, kind, id DESC";

/// One ID per position, in the column of its [`Item`] kind, but for a chat
/// with friends that of its room.
const SET_ORDER: &str = "\
    INSERT INTO croffle.chat_order (position, chat_id, folder_id, room_id) \
    SELECT (n - 1)::integer, CASE WHEN kind = 0 AND r.roster_id IS NULL THEN items.id END, \
        CASE WHEN kind = 1 THEN items.id END, \
        CASE WHEN kind = 2 THEN items.id ELSE r.roster_id END \
    FROM unnest($1::integer[], $2::bigint[]) WITH ORDINALITY AS items (kind, id, n) \
    LEFT JOIN croffle.chat_sessions s ON kind = 0 AND s.id = items.id AND s.room IS NOT NULL \
    LEFT JOIN croffle.people_rooms r ON r.id = s.room";

#[derive(Serialize)]
struct Tree {
    folders: Vec<Folder>,
    chats: Vec<Chat>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    rooms: Vec<Room>,
    order: Vec<Entry>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    auto_organize_undo_ids: Vec<i64>,
}

#[derive(Serialize, sqlx::FromRow)]
struct Room {
    id: i64,
    room_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    folder_id: Option<i64>,
}

#[derive(Serialize, sqlx::FromRow)]
struct Folder {
    id: i64,
    title: String,
    archived: bool,
    closed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent_id: Option<i64>,
}

#[derive(Serialize, sqlx::FromRow)]
struct Chat {
    id: i64,
    /// The room of a chat with friends.
    #[sqlx(default)]
    #[serde(skip_serializing_if = "Option::is_none")]
    room: Option<String>,
    /// Zero for a chat with friends.
    bot_id: i64,
    members: Vec<i64>,
    title: String,
    #[sqlx(default)]
    #[serde(skip)]
    derived_title: bool,
    folder_id: Option<i64>,
    pinned: bool,
    archived: bool,
    hidden: bool,
    activity: i64,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    connected: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    fork: Option<Json<Fork>>,
    /// The last entry of a room from before the user came.
    #[sqlx(default)]
    #[serde(skip_serializing_if = "Option::is_none")]
    history: Option<i64>,
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    last_message: Option<latest::Last>,
}

/// Where a forked chat comes from.
#[derive(Serialize, Deserialize)]
struct Fork {
    chat_id: i64,
    /// The message there after which it goes its own way.
    cursor: i64,
    /// The last event copied into it.
    end: i64,
}

/// An ID is unique only within its kind.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, sqlx::FromRow)]
pub struct Entry {
    pub kind: Item,
    pub id: i64,
}

/// One change of `POST /api/chat/tree`.
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    Chat {
        bot_id: i64,
        members: Vec<i64>,
        title: String,
        #[serde(deserialize_with = "required")]
        folder_id: Option<i64>,
    },
    Folder {
        title: String,
    },
    Rename {
        kind: Editable,
        id: i64,
        title: String,
    },
    Move {
        kind: Item,
        id: i64,
        #[serde(deserialize_with = "required")]
        folder_id: Option<i64>,
    },
    Reorder {
        kind: Item,
        id: i64,
        target_kind: Item,
        target_id: i64,
        after: bool,
    },
    Pin {
        id: i64,
        pinned: bool,
    },
    Archive {
        kind: Editable,
        id: i64,
        archived: bool,
    },
    Fold {
        id: i64,
        closed: bool,
    },
    Hide {
        id: i64,
        hidden: bool,
    },
    // Braces: serde ignores unknown fields of a unit variant.
    Organize {},
    UndoOrganize {
        id: i64,
    },
}

/// What stands in the list. The numbers are used by [`ORDER`] and [`SET_ORDER`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[repr(i32)]
pub enum Item {
    Chat = 0,
    Folder = 1,
    Room = 2,
}

/// Only private chats and folders can be renamed or archived.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Editable {
    Chat,
    Folder,
}

impl Editable {
    fn rename(self) -> &'static str {
        match self {
            Self::Chat => {
                "UPDATE croffle.sessions SET title = $2, auto_title = false \
                 WHERE id = $1 AND NOT channel_only"
            }
            Self::Folder => "UPDATE croffle.chat_folders SET title = $2 WHERE id = $1",
        }
    }

    fn archive(self) -> &'static str {
        match self {
            Self::Chat => {
                "UPDATE croffle.chat_sessions SET archived = $2, hidden = hidden AND NOT $2 \
                 WHERE id = $1 AND NOT channel_only"
            }
            Self::Folder => "UPDATE croffle.chat_folders SET archived = $2 WHERE id = $1",
        }
    }
}

const MOVE_CHAT: &str = "UPDATE croffle.chat_sessions SET folder_id = $2, placed_by_hand = true \
     WHERE id = $1 AND NOT channel_only";
/// Updating the view excludes closed rooms and worker copies just as on read.
const MOVE_ROOM: &str = "UPDATE croffle.roster_rooms SET folder_id = $2 WHERE roster_id = $1";
const PIN: &str = "UPDATE croffle.chat_sessions SET pinned = $2 WHERE id = $1 AND NOT channel_only";
const FOLD: &str = "UPDATE croffle.chat_folders SET closed = $2 WHERE id = $1";
/// Shown again, a chat leaves an archived folder for the root, as
/// [`UNARCHIVE`] does, or it would go from one hidden place to another.
const HIDE: &str = "\
    UPDATE croffle.chat_sessions s SET hidden = $2, archived = s.archived AND NOT $2, \
        folder_id = CASE WHEN s.hidden AND NOT $2 AND EXISTS ( \
            SELECT 1 FROM croffle.archived_chat_folders f WHERE f.id = s.folder_id \
        ) THEN NULL ELSE s.folder_id END \
    WHERE s.id = $1 AND NOT s.channel_only";

/// Under the tree lock, a non-root move must reach a root from the proposed
/// parent without crossing the moving folder. Count the whole subtree, not
/// just its root, against the eight levels. An invalid move updates no row.
const MOVE_FOLDER: &str = "\
    WITH RECURSIVE ancestors(id, parent_id, depth) AS ( \
        SELECT id, parent_id, 1 FROM croffle.chat_folders WHERE id = $2 AND id <> $1 \
        UNION ALL \
        SELECT f.id, f.parent_id, a.depth + 1 FROM croffle.chat_folders f \
        JOIN ancestors a ON f.id = a.parent_id WHERE f.id <> $1 \
    ), subtree(id, height) AS ( \
        SELECT id, 1 FROM croffle.chat_folders WHERE id = $1 \
        UNION ALL \
        SELECT f.id, s.height + 1 FROM croffle.chat_folders f \
        JOIN subtree s ON f.parent_id = s.id \
    ) \
    UPDATE croffle.chat_folders SET parent_id = $2 WHERE id = $1 AND ( \
        $2 IS NULL OR (SELECT depth FROM ancestors WHERE parent_id IS NULL) \
            + (SELECT max(height) FROM subtree) <= 8 \
    )";

/// A nullable field that must still be present: with `deserialize_with`,
/// serde reports a missing field instead of defaulting to `None`.
fn required<'de, D: Deserializer<'de>>(value: D) -> Result<Option<i64>, D::Error> {
    Option::deserialize(value)
}

#[derive(Serialize)]
pub struct Changed {
    pub id: i64,
}

/// `GET /api/chat/tree`.
pub async fn get(State(state): State<Services>, request: Request) -> Response {
    let (parts, _) = request.into_parts();
    let read = async {
        api::device(&state, &parts.headers).await?;
        load(&state, posts::listed(&state, &parts.extensions).await?).await
    };
    match read.await {
        Ok(tree) => api::respond(StatusCode::OK, &tree),
        Err(fault) => http::fault(fault),
    }
}

/// Folders, chats with their latest messages, room IDs and the order from
/// one snapshot, as [`get`] answers them. `friends` is whether those with
/// friends are among the chats.
pub async fn load(state: &Services, friends: bool) -> Result<impl Serialize, Fault> {
    let mut tx = state.pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let folders = sqlx::query_as(FOLDERS).fetch_all(&mut *tx).await?;
    let mut chats: Vec<Chat> = sqlx::query_as(CHATS)
        .bind(NEW_CHAT)
        .bind(MAX_TITLE_CHARS as i32)
        .fetch_all(&mut *tx)
        .await?;
    for chat in &mut chats {
        if chat.derived_title {
            chat.title = display_title(&chat.title).into_owned();
        }
    }
    if friends {
        chats.extend(
            sqlx::query_as::<_, Chat>(FRIENDS)
                .fetch_all(&mut *tx)
                .await?,
        );
        chats.sort_unstable_by_key(|chat| chat.id);
    }
    latest::fill(&mut tx, &mut chats, friends).await?;
    let rooms = sqlx::query_as(ROOMS)
        .bind(friends)
        .fetch_all(&mut *tx)
        .await?;
    let order = entries(&mut tx, friends).await?;
    let auto_organize_undo_ids = sqlx::query_scalar(
        "SELECT id FROM croffle.chat_organized \
         WHERE automatic AND created_at > now() - interval '1 hour' ORDER BY id DESC",
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Tree {
        folders,
        chats,
        rooms,
        order,
        auto_organize_undo_ids,
    })
}

/// Refuses `change` when it is about a chat with friends that the page does
/// not know (`friends`) or that cannot change so: its name is that of the
/// room, and one that is over stays in the archive.
async fn check_friends(
    tx: &mut Transaction<'_, Postgres>,
    change: &Change,
    friends: bool,
) -> Result<(), Fault> {
    let (Change::Rename {
        kind: Editable::Chat,
        id,
        ..
    }
    | Change::Move {
        kind: Item::Chat,
        id,
        ..
    }
    | Change::Archive {
        kind: Editable::Chat,
        id,
        ..
    }
    | Change::Pin { id, .. }
    | Change::Hide { id, .. }) = change
    else {
        return Ok(());
    };
    let over: Option<bool> = sqlx::query_scalar(
        "SELECT r.status = 'closed' FROM croffle.chat_sessions s \
         JOIN croffle.people_rooms r ON r.id = s.room WHERE s.id = $1",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?;
    match (over, change) {
        (None, _) => Ok(()),
        (Some(_), Change::Rename { .. }) => Err(Fault::Invalid),
        (Some(_), _) if !friends => Err(Fault::Invalid),
        (
            Some(true),
            Change::Archive {
                archived: false, ..
            }
            | Change::Hide { hidden: true, .. },
        ) => Err(Fault::Conflict),
        (Some(_), _) => Ok(()),
    }
}

/// Applies `change` for `device` with its `chat_tree` event; returns the
/// ID of the item created or changed. `friends` is as in [`load`].
pub async fn apply(
    state: &Services,
    device: i64,
    change: Change,
    friends: bool,
) -> Result<i64, Fault> {
    let mut tx = state.pool.begin().await?;
    lock(&mut tx).await?;
    check_friends(&mut tx, &change, friends).await?;
    // A move may take chats into an archived folder.
    let hides = matches!(
        change,
        Change::Move { .. }
            | Change::Archive { archived: true, .. }
            | Change::Hide { hidden: true, .. }
    );
    let fold = matches!(change, Change::Fold { .. });
    let id = match change {
        Change::Chat {
            bot_id,
            members,
            title,
            folder_id,
        } => create_chat(&mut tx, bot_id, &members, checked(&title)?, folder_id).await?,
        Change::Folder { title } => create_folder(&mut tx, checked(&title)?).await?,
        Change::Rename { kind, id, title } => {
            let title = checked(&title)?;
            update(&mut tx, kind.rename(), id, title).await?
        }
        Change::Move {
            kind,
            id,
            folder_id,
        } => {
            let statement = match kind {
                Item::Chat => MOVE_CHAT,
                Item::Folder => MOVE_FOLDER,
                Item::Room => MOVE_ROOM,
            };
            if kind != Item::Folder {
                check_folder(&mut tx, folder_id).await?;
            }
            update(&mut tx, statement, id, folder_id).await?
        }
        Change::Reorder {
            kind,
            id,
            target_kind,
            target_id,
            after,
        } => {
            let target = Entry {
                kind: target_kind,
                id: target_id,
            };
            reorder(&mut tx, Entry { kind, id }, target, after, friends).await?
        }
        Change::Pin { id, pinned } => update(&mut tx, PIN, id, pinned).await?,
        Change::Archive { kind, id, archived } => {
            update(&mut tx, kind.archive(), id, archived).await?
        }
        Change::Fold { id, closed } => update(&mut tx, FOLD, id, closed).await?,
        Change::Hide { id, hidden } => update(&mut tx, HIDE, id, hidden).await?,
        // `post` runs these itself.
        Change::Organize {} | Change::UndoOrganize { .. } => return Err(Fault::Invalid),
    };
    if hides {
        super::notice::drop_ineligible(&mut tx).await?;
    }
    let event = events::append_in(&mut tx, device, notice()).await?;
    tx.commit().await?;
    if fold {
        // Its event alone has each device read the tree, and only once.
        state.events.notify_of(&event.kind);
    } else {
        state.events.notify();
    }
    Ok(id)
}

/// The device that approved connection `grant` of an external app to `bot`,
/// and the connection's own direct chat, created with its `chat_tree` event
/// if this is the first use and marked `connected_app` for good. A new chat
/// starts hidden as `hidden` says, or by the user's default without it; for
/// one that exists it means nothing.
/// `Unauthorized` when the connection is gone, `Forbidden` when it may not
/// chat, and `Limited` past [`MAX_CHATS`].
pub async fn connected_session(
    state: &Services,
    grant: i64,
    bot: i64,
    hidden: Option<bool>,
) -> Result<(i64, i64), Fault> {
    let known = connection(&state.pool, CONNECTION, grant, bot).await?;
    if let Some(session) = known.session_id {
        return Ok((known.device_id, session));
    }
    let mut tx = state.pool.begin().await?;
    // The device row before the connection, in the order of a revocation.
    oauth::active(&mut tx, known.device_id).await?;
    lock(&mut tx).await?;
    let held = connection(&mut *tx, HOLD_CONNECTION, grant, bot).await?;
    // Another message of the app may have created it meanwhile.
    if let Some(session) = held.session_id {
        return Ok((held.device_id, session));
    }
    let title = connected_title(&held.client_name);
    let hidden = match hidden {
        Some(hidden) => hidden,
        None => hidden::by_default(&mut *tx).await?,
    };
    let session = create_chat(&mut tx, bot, &[], &title, None).await?;
    sqlx::query("UPDATE croffle.sessions SET connected_app = true, hidden = $2 WHERE id = $1")
        .bind(session)
        .bind(hidden)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE croffle.connect_grants SET session_id = $2 WHERE id = $1")
        .bind(grant)
        .bind(session)
        .execute(&mut *tx)
        .await?;
    events::append_in(&mut tx, held.device_id, notice()).await?;
    tx.commit().await?;
    state.events.notify();
    Ok((held.device_id, session))
}

/// Connection `$1` of an external app to bot `$2`.
const CONNECTION: &str = "\
    SELECT device_id, session_id, client_name, 'questions:ask' = ANY (scopes) AS chats \
    FROM croffle.connect_grants WHERE id = $1 AND bot_id = $2 AND expires_at > now()";
/// [`CONNECTION`], kept as it is until the transaction ends.
const HOLD_CONNECTION: &str = "\
    SELECT device_id, session_id, client_name, 'questions:ask' = ANY (scopes) AS chats \
    FROM croffle.connect_grants WHERE id = $1 AND bot_id = $2 AND expires_at > now() \
    FOR UPDATE";

#[derive(sqlx::FromRow)]
struct Connection {
    device_id: i64,
    session_id: Option<i64>,
    client_name: String,
    chats: bool,
}

/// The connection `query` finds, when it may chat.
async fn connection(
    executor: impl PgExecutor<'_>,
    query: &'static str,
    grant: i64,
    bot: i64,
) -> Result<Connection, Fault> {
    let found: Connection = sqlx::query_as(query)
        .bind(grant)
        .bind(bot)
        .fetch_optional(executor)
        .await?
        .ok_or(Fault::Unauthorized)?;
    if found.chats {
        Ok(found)
    } else {
        Err(Fault::Forbidden)
    }
}

/// The direct chat in which `bot` does the hidden work of the bot `peer`,
/// created hidden, named after `name`, that of `peer`, with its `chat_tree`
/// event stored as `device`, on first use. Later on the user may have shown
/// or archived it, which stays. `Limited` past [`MAX_CHATS`]. The caller holds
/// [`lock`], taken before any row, and commits and notifies.
pub(super) async fn work_chat(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    peer: i64,
    name: &str,
    device: i64,
) -> Result<i64, Fault> {
    let known: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM croffle.sessions WHERE bot_id = $1 AND peer_bot = $2 FOR KEY SHARE",
    )
    .bind(bot)
    .bind(peer)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(chat) = known {
        return Ok(chat);
    }
    let chat = create_chat(tx, bot, &[], &marked_title("Bot", name), None).await?;
    sqlx::query("UPDATE croffle.sessions SET peer_bot = $2, hidden = true WHERE id = $1")
        .bind(chat)
        .bind(peer)
        .execute(&mut **tx)
        .await?;
    events::append_in(tx, device, notice()).await?;
    Ok(chat)
}

/// Title of the chat of the external app `app`, whose name is its own
/// claim: always marked as MCP.
fn connected_title(app: &str) -> String {
    marked_title("MCP", app)
}

/// `mark · name`, cut to [`MAX_TITLE_CHARS`]. A name that makes no valid
/// title is left out.
fn marked_title(mark: &str, name: &str) -> String {
    let mut title = format!("{mark} · {}", name.trim());
    if title.chars().count() > MAX_TITLE_CHARS {
        title = title
            .chars()
            .take(MAX_TITLE_CHARS - 1)
            .chain(['…'])
            .collect();
    }
    if title.chars().any(invisible) || checked(&title).is_err() {
        return mark.to_owned();
    }
    title
}

/// Opens the chat for one run of a schedule of chat `home`, with the same bots
/// and in the same folder, or at the root when that one or a folder around it
/// is archived, hidden like `home`, and with the `chat_tree` event stored as `device`. `title` is
/// a [`scheduled_title`]; `schedule` is the schedule while it goes on
/// repeating. The caller holds [`lock`], found at least [`RESERVED_CHATS`]
/// [`places`], and commits and notifies.
pub async fn scheduled_chat(
    tx: &mut Transaction<'_, Postgres>,
    home: i64,
    schedule: Option<i64>,
    title: &str,
    device: i64,
) -> Result<i64, Fault> {
    let (bot, members, folder, hidden): (i64, Vec<i64>, Option<i64>, bool) = sqlx::query_as(
        "SELECT s.bot_id, s.members, CASE WHEN NOT EXISTS ( \
             SELECT 1 FROM croffle.archived_chat_folders f WHERE f.id = s.folder_id \
         ) THEN s.folder_id END, s.hidden FROM croffle.sessions s WHERE s.id = $1",
    )
    .bind(home)
    .fetch_one(&mut **tx)
    .await?;
    let chat = create_chat(tx, bot, &members, title, folder).await?;
    if schedule.is_some() || hidden {
        sqlx::query("UPDATE croffle.sessions SET schedule_id = $2, hidden = $3 WHERE id = $1")
            .bind(chat)
            .bind(schedule)
            .bind(hidden)
            .execute(&mut **tx)
            .await?;
    }
    events::append_in(tx, device, notice()).await?;
    Ok(chat)
}

/// Opens the chat for a fork of chat `source`, with the same bots, notes and
/// title, right after it in the order and in the same folder, or at the root
/// when that one or a folder around it is archived. A primary chat goes by its
/// bot's name, so its fork is named by its first message. The caller holds
/// [`lock`], stores the `chat_tree` event, commits and notifies.
pub async fn forked_chat(tx: &mut Transaction<'_, Postgres>, source: i64) -> Result<i64, Fault> {
    let (bot, members, folder, title): (i64, Vec<i64>, Option<i64>, String) = sqlx::query_as(
        "SELECT s.bot_id, s.members, CASE WHEN NOT EXISTS ( \
             SELECT 1 FROM croffle.archived_chat_folders f WHERE f.id = s.folder_id \
         ) THEN s.folder_id END, CASE WHEN s.is_primary THEN $2 ELSE s.title END \
         FROM croffle.sessions s WHERE s.id = $1",
    )
    .bind(source)
    .bind(NEW_CHAT)
    .fetch_one(&mut **tx)
    .await?;
    let chat = create_chat(tx, bot, &members, &title, folder).await?;
    sqlx::query(
        "UPDATE croffle.sessions f SET notes = s.notes, notes_version = s.notes_version \
         FROM croffle.sessions s WHERE f.id = $1 AND s.id = $2",
    )
    .bind(chat)
    .bind(source)
    .execute(&mut **tx)
    .await?;
    // So that it is found there wherever it does not stand under its source.
    let [fork, source] = [chat, source].map(|id| Entry {
        kind: Item::Chat,
        id,
    });
    reorder(tx, fork, source, true, true).await?;
    Ok(chat)
}

/// Title of the chat for one run of the scheduled `prompt`, due at the local
/// wall time `due` (`YYYY-MM-DDTHH:MM:SS`): the start of the prompt on one
/// line, then the date and time. A start that makes no valid title is
/// replaced.
pub fn scheduled_title(prompt: &str, due: &str) -> String {
    let when = format!(" · {} {}", &due[5..10], &due[11..16]);
    let room = MAX_TITLE_CHARS - when.chars().count();
    let mut start = latest::one_line(prompt, room + 1);
    if start.chars().count() > room {
        start = start.chars().take(room - 1).chain(['…']).collect();
    }
    let title = format!("{start}{when}");
    if start.is_empty() || checked(&title).is_err() {
        return format!("Scheduled{when}");
    }
    title
}

/// Shows chat `$1` again when it or a folder around it is archived. Clearing
/// its own flag is not enough in an archived folder, so it leaves that one
/// for the root; the folder and everything else in it stay hidden. Its pin,
/// title and place in the order stay, and `placed_by_hand` too, as nobody
/// moved it. A chat that is hidden goes on so.
const UNARCHIVE: &str = "\
    UPDATE croffle.sessions s SET archived = false, \
        folder_id = CASE WHEN folder.archived THEN NULL ELSE s.folder_id END \
    FROM (SELECT EXISTS ( \
        SELECT 1 FROM croffle.archived_chat_folders f \
        JOIN croffle.sessions c ON c.folder_id = f.id WHERE c.id = $1 \
    ) AS archived) folder \
    WHERE s.id = $1 AND NOT s.channel_only AND NOT s.hidden \
        AND (s.archived OR folder.archived)";

/// Brings chat `session` back into the list if it is archived, with the
/// `chat_tree` event stored as `device`; any other chat is
/// left alone, without an event. The caller holds [`lock`], taken before
/// any row, and the session row, and commits and notifies.
pub async fn unarchive(
    tx: &mut Transaction<'_, Postgres>,
    session: i64,
    device: i64,
) -> Result<(), Fault> {
    let shown = sqlx::query(UNARCHIVE)
        .bind(session)
        .execute(&mut **tx)
        .await?
        .rows_affected();
    if shown > 0 {
        events::append_in(tx, device, notice()).await?;
    }
    Ok(())
}

/// Makes `tx` the only one changing the tree until it ends.
pub async fn lock(tx: &mut Transaction<'_, Postgres>) -> Result<(), Fault> {
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(TREE_LOCK)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Names chat `session` `title` when it still waits for an automatic
/// title, with the `chat_tree` event stored as `device`; `Conflict` when it
/// does not. The title is checked like a rename's, and [`NEW_CHAT`] in any
/// letter case is `Invalid`.
///
/// Takes no tree lock: the one conditional update locks the session row,
/// which a concurrent rename also updates, so whichever commits second
/// sees the other's outcome. The caller commits and notifies.
pub async fn set_auto_title(
    tx: &mut Transaction<'_, Postgres>,
    session: i64,
    title: &str,
    device: i64,
) -> Result<(), Fault> {
    let title = checked(title)?;
    if title.eq_ignore_ascii_case(NEW_CHAT) {
        return Err(Fault::Invalid);
    }
    let named = sqlx::query(
        "UPDATE croffle.sessions SET title = $2, auto_title = false WHERE id = $1 AND auto_title",
    )
    .bind(session)
    .bind(title)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    if named == 0 {
        return Err(Fault::Conflict);
    }
    events::append_in(tx, device, notice()).await?;
    Ok(())
}

/// The `chat_tree` event of a change: everything but its kind empty, so it
/// shows in no chat and carries no title.
pub fn notice() -> v1::Event {
    v1::Event {
        kind: "chat_tree".to_owned(),
        ..v1::Event::default()
    }
}

/// `title` trimmed, when it is 1 to [`MAX_TITLE_CHARS`] characters without
/// control characters or credentials.
pub fn checked(title: &str) -> Result<&str, Fault> {
    let title = title.trim();
    let chars = title.chars().count();
    if chars == 0 || chars > MAX_TITLE_CHARS || title.chars().any(char::is_control) {
        return Err(Fault::Invalid);
    }
    guard::check(title)?;
    Ok(title)
}

/// A new bot gets one primary session and a separate archived direct
/// session for each reviewed chat. Take the tree lock before the event
/// lock. Allocate IDs in request order, including for repeated titles.
pub async fn bot_chats(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    titles: &[&str],
) -> Result<(i64, Vec<i64>), Fault> {
    lock(tx).await?;
    capacity(tx, 1 + titles.len()).await?;
    let primary =
        sqlx::query_scalar("INSERT INTO croffle.sessions (bot_id) VALUES ($1) RETURNING id")
            .bind(bot)
            .fetch_one(&mut **tx)
            .await?;
    if titles.is_empty() {
        return Ok((primary, Vec::new()));
    }
    let ids = sqlx::query_scalar(
        "WITH added AS ( \
             INSERT INTO croffle.sessions (bot_id, is_primary, archived, title) \
             SELECT $1, false, true, title FROM unnest($2::text[]) WITH ORDINALITY AS t(title, n) \
             ORDER BY n RETURNING id \
         ) SELECT id FROM added ORDER BY id",
    )
    .bind(bot)
    .bind(titles)
    .fetch_all(&mut **tx)
    .await?;
    Ok((primary, ids))
}

/// How many more chats [`MAX_CHATS`] allows. All writers of listed sessions
/// hold the tree lock through commit.
pub async fn places(tx: &mut Transaction<'_, Postgres>) -> Result<i64, Fault> {
    let chats: i64 =
        sqlx::query_scalar("SELECT count(*) FROM croffle.sessions WHERE NOT channel_only")
            .fetch_one(&mut **tx)
            .await?;
    Ok(MAX_CHATS - chats)
}

/// `Limited` without [`places`] for `count` more chats.
async fn capacity(tx: &mut Transaction<'_, Postgres>, count: usize) -> Result<(), Fault> {
    if places(tx).await? < count as i64 {
        return Err(Fault::Limited);
    }
    Ok(())
}

/// Creates a direct chat of `bot_id` (no `members`) or a group chat of
/// `members` led by `bot_id`, never primary. Titled [`NEW_CHAT`], it waits
/// for an automatic title.
async fn create_chat(
    tx: &mut Transaction<'_, Postgres>,
    bot_id: i64,
    members: &[i64],
    title: &str,
    folder_id: Option<i64>,
) -> Result<i64, Fault> {
    let known = if members.is_empty() {
        bots_exist(tx, &[bot_id]).await?
    } else {
        let mut distinct = members.to_vec();
        distinct.sort_unstable();
        distinct.dedup();
        (MIN_MEMBERS..=MAX_MEMBERS).contains(&members.len())
            && distinct.len() == members.len()
            && members.contains(&bot_id)
            && bots_exist(tx, &distinct).await?
    };
    if !known {
        return Err(Fault::Invalid);
    }
    check_folder(tx, folder_id).await?;
    capacity(tx, 1).await?;
    Ok(sqlx::query_scalar(
        "INSERT INTO croffle.sessions \
             (bot_id, is_primary, members, title, folder_id, auto_title, placed_by_hand) \
         VALUES ($1, false, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(bot_id)
    .bind(members)
    .bind(title)
    .bind(folder_id)
    .bind(title == NEW_CHAT)
    .bind(folder_id.is_some())
    .fetch_one(&mut **tx)
    .await?)
}

/// Inserts a folder with the checked `title`.
pub async fn create_folder(tx: &mut Transaction<'_, Postgres>, title: &str) -> Result<i64, Fault> {
    let folders: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.chat_folders")
        .fetch_one(&mut **tx)
        .await?;
    if folders >= MAX_FOLDERS {
        return Err(Fault::Limited);
    }
    Ok(
        sqlx::query_scalar("INSERT INTO croffle.chat_folders (title) VALUES ($1) RETURNING id")
            .bind(title)
            .fetch_one(&mut **tx)
            .await?,
    )
}

/// Places `item` just after or before `target` in the order and stores the
/// whole order; returns the ID of `item`. `Invalid` when either does not
/// exist or both are the same. `friends` is as in [`load`].
async fn reorder(
    tx: &mut Transaction<'_, Postgres>,
    item: Entry,
    target: Entry,
    after: bool,
    friends: bool,
) -> Result<i64, Fault> {
    let mut order = entries(tx, friends).await?;
    let from = order
        .iter()
        .position(|entry| *entry == item)
        .ok_or(Fault::Invalid)?;
    order.remove(from);
    // Gone when it is `item` itself.
    let to = order
        .iter()
        .position(|entry| *entry == target)
        .ok_or(Fault::Invalid)?;
    order.insert(to + usize::from(after), item);
    save_order(tx, &order).await?;
    Ok(item.id)
}

/// Replaces the whole order under the tree lock.
pub async fn save_order(tx: &mut Transaction<'_, Postgres>, order: &[Entry]) -> Result<(), Fault> {
    let (kinds, ids): (Vec<_>, Vec<_>) = order
        .iter()
        .map(|entry| (entry.kind as i32, entry.id))
        .unzip();
    sqlx::query("DELETE FROM croffle.chat_order")
        .execute(&mut **tx)
        .await?;
    sqlx::query(SET_ORDER)
        .bind(kinds)
        .bind(ids)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Every listed item once, in order (see [`ORDER`]). `friends` is as in
/// [`load`].
pub async fn entries(
    tx: &mut Transaction<'_, Postgres>,
    friends: bool,
) -> Result<Vec<Entry>, Fault> {
    Ok(sqlx::query_as(ORDER)
        .bind(friends)
        .fetch_all(&mut **tx)
        .await?)
}

/// Runs `statement`, which sets the item `$1` to `$2`, and returns `id`;
/// `Invalid` when the item does not exist.
async fn update<T>(
    tx: &mut Transaction<'_, Postgres>,
    statement: &'static str,
    id: i64,
    value: T,
) -> Result<i64, Fault>
where
    T: Send + for<'t> sqlx::Encode<'t, Postgres> + sqlx::Type<Postgres>,
{
    let changed = sqlx::query(statement)
        .bind(id)
        .bind(value)
        .execute(&mut **tx)
        .await?
        .rows_affected();
    if changed == 0 {
        return Err(Fault::Invalid);
    }
    Ok(id)
}

/// Whether every bot in `ids`, which holds no duplicates, exists.
async fn bots_exist(tx: &mut Transaction<'_, Postgres>, ids: &[i64]) -> Result<bool, Fault> {
    let found: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.bots WHERE id = ANY ($1)")
        .bind(ids)
        .fetch_one(&mut **tx)
        .await?;
    Ok(usize::try_from(found).is_ok_and(|found| found == ids.len()))
}

/// `Invalid` when `folder` does not exist (`None`: in no folder).
async fn check_folder(
    tx: &mut Transaction<'_, Postgres>,
    folder: Option<i64>,
) -> Result<(), Fault> {
    let Some(folder) = folder else {
        return Ok(());
    };
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM croffle.chat_folders WHERE id = $1)")
            .bind(folder)
            .fetch_one(&mut **tx)
            .await?;
    if exists { Ok(()) } else { Err(Fault::Invalid) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_message_samples_decode_before_the_title_cut() {
        let raw = format!("{}#[42:선택%40봇%23제목] 끝", "가".repeat(76));
        assert_eq!(display_title(&raw), format!("{}#선택@", "가".repeat(76)));
        assert_eq!(display_title("#[1:%23%5B2:literal%5D]"), "##[2:literal]");
        assert_eq!(display_title("#[42:unfinished"), "#[42:unfinished");
        let clipped = format!("{} #[42:unfinished", "가".repeat(1935));
        assert_eq!(display_title(&clipped), "가".repeat(MAX_TITLE_CHARS));
        assert_eq!(display_title("#[01:invalid]"), "#[01:invalid]");
        // A control invalidates a token before the ordinary one-line pass.
        assert_eq!(display_title("#[42:a\nb]"), "#[42:a b]");
        // A bounded raw sample can end before the link, after a long run
        // of whitespace. It still needs the normal title cap/normalization.
        assert_eq!(display_title(&format!("앞{}", " ".repeat(1943))), "앞");
        let ordinary = "가".repeat(120);
        assert!(matches!(display_title(&ordinary), Cow::Borrowed(shown) if shown == ordinary));
    }

    #[test]
    fn a_connected_chat_always_gets_a_valid_marked_title() {
        assert_eq!(connected_title(" Desk app "), "MCP · Desk app");
        assert_eq!(connected_title(NEW_CHAT), "MCP · New chat");
        let fits = "가".repeat(MAX_TITLE_CHARS - "MCP · ".chars().count());
        assert_eq!(connected_title(&fits), format!("MCP · {fits}"));
        let cut = connected_title(&format!("{fits}가"));
        assert_eq!(cut.chars().count(), MAX_TITLE_CHARS);
        assert!(cut.starts_with("MCP · 가") && cut.ends_with("가…"), "{cut}");
        for hostile in ["a\nb", "a\u{202E}b", "password: hunter22x"] {
            assert_eq!(connected_title(hostile), "MCP");
        }
    }

    #[test]
    fn a_scheduled_chat_is_titled_by_its_prompt_and_due_time() {
        const DUE: &str = "2026-12-31T09:05:00";
        let title = |prompt: &str| scheduled_title(prompt, DUE);
        assert_eq!(title(" 뉴스\n 정리해 줘 "), "뉴스 정리해 줘 · 12-31 09:05");
        let room = MAX_TITLE_CHARS - " · 12-31 09:05".chars().count();
        let fits = "가".repeat(room);
        assert_eq!(title(&fits), format!("{fits} · 12-31 09:05"));
        let cut = title(&format!("{fits}가"));
        assert_eq!(cut.chars().count(), MAX_TITLE_CHARS);
        assert!(cut.ends_with("가… · 12-31 09:05"), "{cut}");
        for bare in ["\u{1}", "password: hunter22x"] {
            assert_eq!(title(bare), "Scheduled · 12-31 09:05");
        }
    }
}
