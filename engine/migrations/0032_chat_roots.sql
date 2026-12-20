-- One list of chats (engine/src/chat/tree.rs): bots and group chats are
-- roots side by side, in an order people choose, and a group chat holds
-- any number of sessions and folders, as a bot holds its direct chats.
--
-- A group is identified by its root session, the session that created it:
--   root        members lists the bots, group_id is NULL, and group_title
--               names the group, apart from the session's own title;
--   additional  group_id is the root's ID, with the root's lead (bot_id)
--               and members; group_title is NULL.
-- A session's group is coalesce(group_id, id). Neither group_id nor the
-- bots of a session ever change, so a session never leaves its group.
-- Every group session from before this migration becomes the root of its
-- own group, even when another one has the same members, its group_title
-- being its title. A session inserted with members and without group_id
-- or group_title becomes a root titled like the session.
--
-- Folders now belong to one bot (bot_id) or to one group (group_id, the
-- group's root). The scope of a session or folder is its bot's ID, or the
-- negated group ID, so the composite keys keep every chat and folder
-- within its own root. The old shared group folders are split: each goes
-- to the lowest group whose chat lies under it and keeps its ID, and every
-- other group with a chat under it gets a copy of it (title and archived
-- flag) at the same place in its own folders. A folder holding no group
-- chat follows its parent's group, and a top-level one goes to the lowest
-- group. Without any group chat, the old group folders keep neither bot
-- nor group (scope 0): they are unassigned and hidden, no chat can enter
-- them, and the first group created adopts them all. No other folder ever
-- lacks both.
--
-- `chat_roots` holds the order of the roots, positions from 0 up. It may
-- miss roots: they follow the listed ones, bots by ID and then groups by
-- ID. The engine rewrites the whole list on each reorder, under its tree
-- lock, and checks that a listed group is a root.

ALTER TABLE croffle.sessions DROP CONSTRAINT sessions_folder;
ALTER TABLE croffle.chat_folders DROP CONSTRAINT chat_folders_parent_id_scope_fkey;

ALTER TABLE croffle.sessions
    ADD COLUMN group_id bigint REFERENCES croffle.sessions (id),
    ADD COLUMN group_title text CHECK (char_length(group_title) BETWEEN 1 AND 80);

UPDATE croffle.sessions SET group_title = title WHERE cardinality(members) > 0;

ALTER TABLE croffle.sessions
    ADD CONSTRAINT sessions_group_root CHECK (
        (group_id IS NULL OR (cardinality(members) > 0 AND group_id <> id))
        AND (group_title IS NOT NULL) = (cardinality(members) > 0 AND group_id IS NULL)
    ),
    ALTER COLUMN scope SET EXPRESSION AS (
        CASE WHEN cardinality(members) = 0 THEN bot_id ELSE -coalesce(group_id, id) END
    );

CREATE INDEX sessions_group ON croffle.sessions (group_id) WHERE group_id IS NOT NULL;

ALTER TABLE croffle.chat_folders
    ADD COLUMN group_id bigint REFERENCES croffle.sessions (id),
    ADD CONSTRAINT chat_folders_one_scope CHECK (bot_id IS NULL OR group_id IS NULL);

DO $$
DECLARE
    first_group bigint := (SELECT min(id) FROM croffle.sessions WHERE cardinality(members) > 0);
    item record;
    copy bigint;
BEGIN
    IF first_group IS NULL THEN
        RETURN;
    END IF;

    -- The old group folders from the top down.
    CREATE TEMP TABLE chat_depths ON COMMIT DROP AS
    WITH RECURSIVE down (id, depth) AS (
        SELECT id, 1 FROM croffle.chat_folders WHERE bot_id IS NULL AND parent_id IS NULL
        UNION ALL
        SELECT f.id, down.depth + 1
        FROM croffle.chat_folders f JOIN down ON f.parent_id = down.id
    ) SELECT id, depth FROM down;

    -- Each group with each folder at or above its chat.
    CREATE TEMP TABLE chat_paths ON COMMIT DROP AS
    WITH RECURSIVE up (group_id, folder_id) AS (
        SELECT id, folder_id FROM croffle.sessions
        WHERE cardinality(members) > 0 AND folder_id IS NOT NULL
        UNION
        SELECT up.group_id, f.parent_id
        FROM up JOIN croffle.chat_folders f ON f.id = up.folder_id
        WHERE f.parent_id IS NOT NULL
    ) SELECT group_id, folder_id FROM up;

    FOR item IN
        SELECT f.id, f.parent_id FROM croffle.chat_folders f JOIN chat_depths d USING (id)
        ORDER BY d.depth, f.id
    LOOP
        UPDATE croffle.chat_folders SET group_id = coalesce(
            (SELECT min(p.group_id) FROM chat_paths p WHERE p.folder_id = item.id),
            (SELECT o.group_id FROM croffle.chat_folders o WHERE o.id = item.parent_id),
            first_group
        ) WHERE id = item.id;
    END LOOP;

    -- Copies of the folders other groups need, parents first.
    CREATE TEMP TABLE chat_copies (
        group_id bigint,
        folder_id bigint,
        copy_id bigint NOT NULL,
        PRIMARY KEY (group_id, folder_id)
    ) ON COMMIT DROP;

    FOR item IN
        SELECT p.group_id, f.id, f.parent_id, f.title, f.archived, f.created_at
        FROM chat_paths p
        JOIN croffle.chat_folders f ON f.id = p.folder_id
        JOIN chat_depths d ON d.id = f.id
        WHERE f.group_id <> p.group_id
        ORDER BY p.group_id, d.depth
    LOOP
        INSERT INTO croffle.chat_folders (group_id, parent_id, title, archived, created_at)
        VALUES (
            item.group_id,
            (SELECT c.copy_id FROM chat_copies c
             WHERE c.group_id = item.group_id AND c.folder_id = item.parent_id),
            item.title,
            item.archived,
            item.created_at
        ) RETURNING id INTO copy;
        INSERT INTO chat_copies VALUES (item.group_id, item.id, copy);
    END LOOP;

    -- A kept folder under another group's folder moves under its copy.
    UPDATE croffle.chat_folders f SET parent_id = c.copy_id
    FROM croffle.chat_folders p, chat_copies c
    WHERE p.id = f.parent_id AND p.group_id <> f.group_id
        AND c.group_id = f.group_id AND c.folder_id = p.id;

    UPDATE croffle.sessions s SET folder_id = c.copy_id
    FROM croffle.chat_folders f, chat_copies c
    WHERE cardinality(s.members) > 0 AND f.id = s.folder_id AND f.group_id <> s.id
        AND c.group_id = s.id AND c.folder_id = f.id;

    DROP TABLE chat_depths, chat_paths, chat_copies;
END
$$;

ALTER TABLE croffle.chat_folders
    ALTER COLUMN scope SET EXPRESSION AS (coalesce(bot_id, -group_id, 0)),
    ADD CONSTRAINT chat_folders_parent_id_scope_fkey
        FOREIGN KEY (parent_id, scope) REFERENCES croffle.chat_folders (id, scope);

ALTER TABLE croffle.sessions
    ADD CONSTRAINT sessions_folder
        FOREIGN KEY (folder_id, scope) REFERENCES croffle.chat_folders (id, scope);

CREATE INDEX chat_folders_group ON croffle.chat_folders (group_id) WHERE group_id IS NOT NULL;

-- A root session gets its group title, an additional one joins a root with
-- the same bots, and no session changes its group.
CREATE FUNCTION croffle.sessions_group() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'UPDATE' THEN
        IF NEW.group_id IS DISTINCT FROM OLD.group_id THEN
            RAISE EXCEPTION 'a chat keeps its group' USING ERRCODE = '55000';
        END IF;
    ELSIF NEW.group_id IS NULL THEN
        IF cardinality(NEW.members) > 0 THEN
            NEW.group_title := coalesce(NEW.group_title, NEW.title);
        END IF;
    ELSIF NOT EXISTS (
        SELECT 1 FROM croffle.sessions r
        WHERE r.id = NEW.group_id AND r.group_id IS NULL AND cardinality(r.members) > 0
            AND r.bot_id = NEW.bot_id AND r.members = NEW.members
    ) THEN
        RAISE EXCEPTION 'a group chat joins a group root with its bots' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$$;

CREATE TRIGGER sessions_group_insert
BEFORE INSERT ON croffle.sessions
FOR EACH ROW EXECUTE FUNCTION croffle.sessions_group();

CREATE TRIGGER sessions_group_fixed
BEFORE UPDATE OF group_id ON croffle.sessions
FOR EACH ROW EXECUTE FUNCTION croffle.sessions_group();

-- A new folder has a bot or a group; a folder's group is a group root and
-- only an unassigned folder gains one.
CREATE FUNCTION croffle.chat_folders_group() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'INSERT' AND NEW.bot_id IS NULL AND NEW.group_id IS NULL THEN
        RAISE EXCEPTION 'a folder has a bot or a group' USING ERRCODE = '23514';
    END IF;
    IF TG_OP = 'UPDATE' AND OLD.group_id IS NOT NULL
        AND NEW.group_id IS DISTINCT FROM OLD.group_id
    THEN
        RAISE EXCEPTION 'a folder keeps its scope' USING ERRCODE = '55000';
    END IF;
    IF NEW.group_id IS NOT NULL AND NOT EXISTS (
        SELECT 1 FROM croffle.sessions r
        WHERE r.id = NEW.group_id AND r.group_id IS NULL AND cardinality(r.members) > 0
    ) THEN
        RAISE EXCEPTION 'a folder belongs to a group root' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$$;

CREATE TRIGGER chat_folders_group_insert
BEFORE INSERT ON croffle.chat_folders
FOR EACH ROW EXECUTE FUNCTION croffle.chat_folders_group();

CREATE TRIGGER chat_folders_group_fixed
BEFORE UPDATE OF group_id ON croffle.chat_folders
FOR EACH ROW EXECUTE FUNCTION croffle.chat_folders_group();

CREATE TABLE croffle.chat_roots (
    position integer PRIMARY KEY CHECK (position >= 0),
    bot_id bigint UNIQUE REFERENCES croffle.bots (id),
    group_id bigint UNIQUE REFERENCES croffle.sessions (id),
    CHECK ((bot_id IS NULL) <> (group_id IS NULL))
);
