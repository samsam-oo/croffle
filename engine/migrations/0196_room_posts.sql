-- Posts of friend and group chats in the chat log.
--
-- Every participant's log gets one row per entry of a room, in a chat of its
-- own that shows the room. The document (local_rooms.timeline and its copies
-- in people_rooms) stays the truth; engine/src/people/log.rs copies from it.
--
-- room_seq: the number of the entry in its room, its place in the document
-- plus one and so the same on every server. Zero for everything else.
-- author: the account that wrote it, or whose bot did.
-- author_bot: that bot in its owner's numbering, zero for a person, and -1 for
-- the only bot of someone who had left before this server joined the room, who
-- never told it the number.
-- post: the rest of the public entry (`Post` in engine/src/events.rs).
--
-- Such a row has actor 0, "not one of this account's devices", and bot 0,
-- since a friend's bot may have the number of one's own. The constant defaults
-- fill existing events without rewriting the table.
SELECT set_config('croffle.workspace', 'primary', true);

ALTER TABLE croffle.event_records
    ADD COLUMN room_seq bigint NOT NULL DEFAULT 0 CHECK (room_seq >= 0),
    ADD COLUMN author text,
    ADD COLUMN author_bot bigint NOT NULL DEFAULT 0 CHECK (author_bot >= -1),
    ADD COLUMN post jsonb,
    ADD CONSTRAINT events_room CHECK (
        CASE WHEN room_seq = 0
            THEN author IS NULL AND author_bot = 0 AND post IS NULL
                AND NOT starts_with(kind, 'post') AND actor_id > 0
            ELSE coalesce(author ~ '^[0-9a-f]{32}$', false)
                AND coalesce(post->>'id' ~ '^[0-9a-f]{32}$', false)
                AND kind ~ '^post(_[a-z]+)?$'
                AND actor_id = 0 AND bot_id = 0 AND session_id > 0
        END
    );
CREATE UNIQUE INDEX events_room_seq
    ON croffle.event_records (workspace_id, session_id, room_seq) WHERE room_seq > 0;
CREATE UNIQUE INDEX events_room_post
    ON croffle.event_records (workspace_id, session_id, (post->>'id')) WHERE kind = 'post';

-- Nobody can move an event to another account's log either.
DROP TRIGGER events_append_only ON croffle.event_records;
CREATE TRIGGER events_append_only
    BEFORE UPDATE OF cursor, actor_id, kind, bot_id, session_id, approval_id, text,
            created_at_ms, image_count, call_id, file_count, reply_to, origin,
            room_seq, author, author_bot, post, workspace_id
        OR DELETE OR TRUNCATE ON croffle.event_records
    FOR EACH STATEMENT EXECUTE FUNCTION croffle.refuse_event_mutation();

-- room: the room a chat shows. It has no bot of the account, so bot_id is null
-- exactly then, and it never runs a turn.
-- history_end: entries up to this number were written before the account
-- joined. They are history to it and no news.
-- ordering: the engine's own copy, which keeps the order whoever leaves. It is
-- in the workspace of the first account, who may have a copy as well.
ALTER TABLE croffle.session_records
    ALTER COLUMN bot_id DROP NOT NULL,
    ADD COLUMN room text CHECK (room ~ '^[0-9a-f]{32}$'),
    ADD COLUMN history_end bigint NOT NULL DEFAULT 0 CHECK (history_end >= 0),
    ADD COLUMN ordering boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT sessions_room CHECK (
        (bot_id IS NULL) = (room IS NOT NULL)
        AND (room IS NOT NULL OR (history_end = 0 AND NOT ordering))
        AND (room IS NULL OR (NOT is_primary AND NOT auto_title AND cardinality(members) = 0
            AND lease IS NULL AND ai_turn IS NULL))
        AND (NOT ordering OR channel_only)
    ),
    DROP CONSTRAINT sessions_title_check,
    -- A room's title may be 120 bytes long.
    ADD CONSTRAINT sessions_title_check CHECK (
        char_length(title) BETWEEN 1 AND CASE WHEN room IS NULL THEN 80 ELSE 120 END
    );
CREATE UNIQUE INDEX sessions_room
    ON croffle.session_records (workspace_id, room, ordering)
    WHERE room IS NOT NULL AND deleted_at IS NULL;

CREATE OR REPLACE FUNCTION croffle.sessions_fixed() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    found_members integer;
BEGIN
    IF TG_OP = 'UPDATE' THEN
        IF (NEW.bot_id, NEW.is_primary, NEW.members, NEW.room, NEW.ordering)
            IS DISTINCT FROM (OLD.bot_id, OLD.is_primary, OLD.members, OLD.room, OLD.ordering)
        THEN
            RAISE EXCEPTION 'a chat keeps its bots' USING ERRCODE = '55000';
        END IF;
    ELSIF NEW.room IS NOT NULL THEN
        RETURN NEW;
    ELSIF cardinality(NEW.members) = 0 THEN
        PERFORM id FROM croffle.bots WHERE id = NEW.bot_id FOR KEY SHARE;
        IF NOT FOUND THEN
            RAISE EXCEPTION 'a chat needs an active bot' USING ERRCODE = '23503';
        END IF;
    ELSE
        PERFORM id FROM croffle.bots WHERE id = ANY (NEW.members) FOR KEY SHARE;
        GET DIAGNOSTICS found_members = ROW_COUNT;
        IF found_members <> cardinality(NEW.members) THEN
            RAISE EXCEPTION 'group members are distinct active bots' USING ERRCODE = '23514';
        END IF;
    END IF;
    RETURN NEW;
END
$$;
DROP TRIGGER sessions_members_fixed ON croffle.session_records;
CREATE TRIGGER sessions_members_fixed
    BEFORE UPDATE OF bot_id, is_primary, members, room, ordering ON croffle.session_records
    FOR EACH ROW EXECUTE FUNCTION croffle.sessions_fixed();

-- The original names go on without rooms, so that every reader, also one
-- written later, leaves a friend's words out unless it asks for them. The two
-- wider views hold both; tests/chats/accounts/social/room_log.rs lists
-- who may name them.
CREATE OR REPLACE VIEW croffle.events WITH (security_invoker = true) AS
SELECT cursor, actor_id, kind, bot_id, session_id, approval_id, text, created_at_ms,
       image_count, call_id, file_count, reply_to, origin
FROM croffle.event_records WHERE hidden_by = 0 AND room_seq = 0;
CREATE VIEW croffle.chat_events WITH (security_invoker = true) AS
SELECT cursor, actor_id, kind, bot_id, session_id, approval_id, text, created_at_ms,
       image_count, call_id, file_count, reply_to, origin, room_seq, author, author_bot, post
FROM croffle.event_records WHERE hidden_by = 0;

CREATE OR REPLACE VIEW croffle.sessions WITH (security_invoker = true) AS
SELECT id, bot_id, lease, lease_expires, created_at, ai_turn, cancel_requested,
       is_primary, members, title, folder_id, pinned, archived, auto_title,
       parallel_turns, placed_by_hand, channel_only, notes, notes_version, connected_app,
       schedule_id, hidden, peer_bot, fork_of, fork_at, fork_end, rewound
FROM croffle.session_records WHERE deleted_at IS NULL AND room IS NULL;
-- At most one chat for each room: the engine's own copy is no account's chat.
CREATE VIEW croffle.chat_sessions WITH (security_invoker = true) AS
SELECT id, bot_id, lease, lease_expires, created_at, ai_turn, cancel_requested,
       is_primary, members, title, folder_id, pinned, archived, auto_title,
       parallel_turns, placed_by_hand, channel_only, notes, notes_version, connected_app,
       schedule_id, hidden, peer_bot, fork_of, fork_at, fork_end, rewound, room, history_end
FROM croffle.session_records WHERE deleted_at IS NULL AND NOT ordering;
GRANT SELECT, INSERT, UPDATE, DELETE ON croffle.chat_events, croffle.chat_sessions
    TO croffle_runtime;

-- The number given to the last entry of the document. Every writer of it gets
-- this without knowing, as with sent_at (0166).
ALTER TABLE croffle.local_rooms
    ADD COLUMN last_seq bigint NOT NULL DEFAULT 0 CHECK (last_seq >= 0);
UPDATE croffle.local_rooms SET last_seq = jsonb_array_length(timeline->'messages');
CREATE FUNCTION croffle.room_last_seq() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.last_seq := jsonb_array_length(NEW.timeline->'messages');
    RETURN NEW;
END
$$;
CREATE TRIGGER room_last_seq BEFORE INSERT OR UPDATE OF timeline ON croffle.local_rooms
    FOR EACH ROW EXECUTE FUNCTION croffle.room_last_seq();

-- Until the list reads the chat, people move the room. Its chat follows, and
-- never keeps a folder from being deleted.
CREATE FUNCTION croffle.room_folder() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        UPDATE croffle.session_records SET folder_id = NULL
        WHERE folder_id = OLD.id AND room IS NOT NULL;
        RETURN OLD;
    END IF;
    UPDATE croffle.session_records SET folder_id = NEW.folder_id
    WHERE room = NEW.id AND NOT ordering AND deleted_at IS NULL;
    RETURN NULL;
END
$$;
CREATE TRIGGER room_folder AFTER UPDATE OF folder_id ON croffle.people_rooms
    FOR EACH ROW WHEN (NEW.folder_id IS DISTINCT FROM OLD.folder_id)
    EXECUTE FUNCTION croffle.room_folder();
CREATE TRIGGER room_folder BEFORE DELETE ON croffle.chat_folders
    FOR EACH ROW EXECUTE FUNCTION croffle.room_folder();
GRANT EXECUTE ON FUNCTION croffle.room_last_seq(), croffle.room_folder() TO croffle_runtime;
