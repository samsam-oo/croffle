-- Chat explorer (engine/src/chat/tree.rs): any number of direct chats per
-- bot, group chats, nested folders, pins, and archiving. A session is one
-- chat room:
--   direct  members is empty and bot_id is the bot it talks to; each bot
--           has exactly one primary direct chat (the one GET /api/bots
--           lists, every row from before this migration and every new
--           bot's), any others are not primary;
--   group   members lists 2 to 64 distinct bots, the lead bot_id among
--           them, and the chat is never primary.
-- The kind, bots, and primary flag of a chat never change.
--
-- Folders hold the chats of one scope: one bot's direct chats (bot_id) or
-- the group chats (bot_id NULL). A chat or folder only ever lives in a
-- folder of its own scope; the composite keys on `scope` (0 for groups)
-- enforce that. Nesting depth and cycles are checked by the engine under
-- its tree lock. `archived` only marks the item itself; clients hide what
-- lies under an archived folder.

CREATE TABLE croffle.chat_folders (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    -- The bot whose direct chats it holds; NULL for group chats.
    bot_id bigint REFERENCES croffle.bots (id),
    parent_id bigint,
    title text NOT NULL CHECK (char_length(title) BETWEEN 1 AND 80),
    archived boolean NOT NULL DEFAULT false,
    scope bigint NOT NULL GENERATED ALWAYS AS (coalesce(bot_id, 0)) STORED,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (id, scope),
    FOREIGN KEY (parent_id, scope) REFERENCES croffle.chat_folders (id, scope),
    CHECK (parent_id <> id)
);

CREATE INDEX chat_folders_parent ON croffle.chat_folders (parent_id);

-- The scope of a folder is fixed.
CREATE FUNCTION croffle.chat_folders_fixed() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.bot_id IS DISTINCT FROM OLD.bot_id THEN
        RAISE EXCEPTION 'a folder keeps its scope' USING ERRCODE = '55000';
    END IF;
    RETURN NEW;
END
$$;

CREATE TRIGGER chat_folders_fixed
BEFORE UPDATE OF bot_id ON croffle.chat_folders
FOR EACH ROW EXECUTE FUNCTION croffle.chat_folders_fixed();

ALTER TABLE croffle.sessions
    DROP CONSTRAINT sessions_bot_id_key,
    ADD COLUMN is_primary boolean NOT NULL DEFAULT true,
    ADD COLUMN members bigint[] NOT NULL DEFAULT '{}',
    ADD COLUMN title text NOT NULL DEFAULT 'General'
        CHECK (char_length(title) BETWEEN 1 AND 80),
    ADD COLUMN folder_id bigint,
    ADD COLUMN pinned boolean NOT NULL DEFAULT false,
    ADD COLUMN archived boolean NOT NULL DEFAULT false;

ALTER TABLE croffle.sessions
    ADD COLUMN scope bigint NOT NULL GENERATED ALWAYS AS (
        CASE WHEN cardinality(members) = 0 THEN bot_id ELSE 0 END
    ) STORED,
    ADD CONSTRAINT sessions_members CHECK (
        cardinality(members) = 0
        OR (
            NOT is_primary
            AND array_ndims(members) = 1
            AND cardinality(members) BETWEEN 2 AND 64
            AND array_position(members, NULL) IS NULL
            AND bot_id = ANY (members)
        )
    ),
    ADD CONSTRAINT sessions_folder
        FOREIGN KEY (folder_id, scope) REFERENCES croffle.chat_folders (id, scope);

-- One primary direct chat per bot.
CREATE UNIQUE INDEX sessions_primary ON croffle.sessions (bot_id) WHERE is_primary;
CREATE INDEX sessions_bot ON croffle.sessions (bot_id, id);

-- Group members are distinct existing bots (bots are never deleted), and a
-- chat keeps its bots and primary flag.
CREATE FUNCTION croffle.sessions_fixed() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'UPDATE' THEN
        IF (NEW.bot_id, NEW.is_primary, NEW.members)
            IS DISTINCT FROM (OLD.bot_id, OLD.is_primary, OLD.members)
        THEN
            RAISE EXCEPTION 'a chat keeps its bots' USING ERRCODE = '55000';
        END IF;
    ELSIF cardinality(NEW.members) > 0
        AND (SELECT count(*) FROM croffle.bots b WHERE b.id = ANY (NEW.members))
            <> cardinality(NEW.members)
    THEN
        RAISE EXCEPTION 'group members are distinct bots' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$$;

CREATE TRIGGER sessions_members_insert
BEFORE INSERT ON croffle.sessions
FOR EACH ROW EXECUTE FUNCTION croffle.sessions_fixed();

CREATE TRIGGER sessions_members_fixed
BEFORE UPDATE OF bot_id, is_primary, members ON croffle.sessions
FOR EACH ROW EXECUTE FUNCTION croffle.sessions_fixed();
