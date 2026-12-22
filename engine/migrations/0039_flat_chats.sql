-- One flat list of chats (engine/src/chat/tree.rs): the chats of every bot
-- and group side by side, with optional folders one level deep that hold
-- any chat, and one order over all chats and folders that people choose.
--
-- Folders no longer belong to a bot or a group and no longer nest. Every
-- folder keeps its ID, title, and chats and moves to the top level. A
-- folder below an archived one becomes archived itself, so what archiving
-- hid stays hidden. The group folders migration 0032 left unassigned become
-- folders like any other.
--
-- Every chat stays, with its bots, group, folder, and history. The first
-- chat of a group still carrying the automatic title "General" takes the
-- group's title, the name it was listed under. Primary chats are unchanged.
--
-- `chat_order` replaces `chat_roots`: positions from 0 up over chats and
-- folders. It may miss items: they come before the listed ones, the newest
-- first. The engine rewrites the whole list on each reorder, under its tree
-- lock. It starts as the old list read from top to bottom: the bots and
-- groups in their order, the folders of each and then its chats, the
-- primary one first and the others by their latest event.
--
-- `placed_by_hand` marks a chat a person moved into or out of a folder;
-- organizing chats automatically leaves it alone. `auto_title` may now also
-- mark a group chat; it still marks no primary one.

CREATE TABLE croffle.chat_order (
    position integer PRIMARY KEY CHECK (position >= 0),
    chat_id bigint UNIQUE REFERENCES croffle.sessions (id) ON DELETE CASCADE,
    folder_id bigint UNIQUE REFERENCES croffle.chat_folders (id) ON DELETE CASCADE,
    CHECK ((chat_id IS NULL) <> (folder_id IS NULL))
);

INSERT INTO croffle.chat_order (position, chat_id, folder_id)
SELECT
    (row_number() OVER (
        ORDER BY r.position NULLS LAST, i.scope <= 0, abs(i.scope),
            i.chat_id IS NOT NULL, i.is_primary DESC, i.activity DESC, i.title,
            i.chat_id DESC, i.folder_id
    ) - 1)::integer,
    i.chat_id,
    i.folder_id
FROM (
    SELECT scope, NULL::bigint AS chat_id, id AS folder_id, false AS is_primary,
        0::bigint AS activity, title
    FROM croffle.chat_folders
    UNION ALL
    SELECT s.scope, s.id, NULL, s.is_primary,
        coalesce((SELECT max(e.cursor) FROM croffle.events e WHERE e.session_id = s.id), 0),
        s.title
    FROM croffle.sessions s
) i
LEFT JOIN croffle.chat_roots r ON coalesce(r.bot_id, -r.group_id) = i.scope;

DROP TABLE croffle.chat_roots;

WITH RECURSIVE down (id, archived) AS (
    SELECT id, archived FROM croffle.chat_folders WHERE parent_id IS NULL
    UNION ALL
    SELECT f.id, f.archived OR down.archived
    FROM croffle.chat_folders f JOIN down ON f.parent_id = down.id
)
UPDATE croffle.chat_folders f SET archived = true
FROM down
WHERE down.id = f.id AND down.archived AND NOT f.archived;

UPDATE croffle.sessions SET title = group_title
WHERE group_title IS NOT NULL AND title = 'General';

DROP TRIGGER chat_folders_fixed ON croffle.chat_folders;
DROP TRIGGER chat_folders_group_insert ON croffle.chat_folders;
DROP TRIGGER chat_folders_group_fixed ON croffle.chat_folders;
DROP FUNCTION croffle.chat_folders_fixed();
DROP FUNCTION croffle.chat_folders_group();

ALTER TABLE croffle.sessions
    DROP CONSTRAINT sessions_folder,
    DROP CONSTRAINT sessions_auto_title,
    DROP COLUMN scope;

ALTER TABLE croffle.chat_folders DROP CONSTRAINT chat_folders_parent_id_scope_fkey;

-- Their indexes and checks go with the columns; `scope` first, which is
-- generated from the others.
ALTER TABLE croffle.chat_folders DROP COLUMN scope;
ALTER TABLE croffle.chat_folders
    DROP COLUMN parent_id,
    DROP COLUMN bot_id,
    DROP COLUMN group_id;

ALTER TABLE croffle.sessions
    ADD COLUMN placed_by_hand boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT sessions_folder
        FOREIGN KEY (folder_id) REFERENCES croffle.chat_folders (id),
    ADD CONSTRAINT sessions_auto_title CHECK (NOT auto_title OR NOT is_primary);
