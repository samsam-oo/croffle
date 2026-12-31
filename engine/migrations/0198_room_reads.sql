-- What the chat list, search, read marks and alerts need to read friend and
-- group chats from the log (engine/src/chat/posts.rs, engine/src/people/reads.rs).
SELECT set_config('croffle.workspace', 'primary', true);

-- The number of the last entry each member has read, which only goes up. It is
-- told to the others, unlike chat_reads and room_reads, which an account's own
-- devices share.
ALTER TABLE croffle.local_members
    ADD COLUMN read_seq bigint NOT NULL DEFAULT 0 CHECK (read_seq >= 0);
-- Each participant's copy of these numbers, by account ID.
ALTER TABLE croffle.people_rooms
    ADD COLUMN reads jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(reads) = 'object');

-- The higher number of each member, whichever copy is older.
CREATE FUNCTION croffle.merge_reads(a jsonb, b jsonb) RETURNS jsonb
LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT
RETURN (
    SELECT coalesce(jsonb_object_agg(id, seq), '{}') FROM (
        SELECT id, max(seq::bigint) AS seq
        FROM (SELECT * FROM jsonb_each_text(a) UNION ALL SELECT * FROM jsonb_each_text(b))
            AS e (id, seq)
        GROUP BY id
    ) m
);
GRANT EXECUTE ON FUNCTION croffle.merge_reads(jsonb, jsonb) TO croffle_runtime;

-- Search reads posts beside events_messages and events_live_trgm (0126, 0140),
-- which stay as they are. Alerts read the newest posts the same way.
CREATE INDEX events_posts ON croffle.event_records (workspace_id, cursor) WHERE kind = 'post';
CREATE INDEX events_post_trgm ON croffle.event_records
    USING gin (croffle.import_words(text) gin_trgm_ops) WHERE kind = 'post';
-- Whether someone chose the name of a room, without reading its posts.
CREATE INDEX events_post_notes ON croffle.event_records (workspace_id, session_id)
    WHERE kind = 'post_note';

-- The folder of a room and that of its chat are the same, whichever is moved:
-- room_folder has the other direction. So nothing is lost when rooms are read
-- from the document again. The place in the order is chat_order.room_id either way.
CREATE FUNCTION croffle.room_chat_folder() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    UPDATE croffle.people_rooms SET folder_id = NEW.folder_id
    WHERE id = NEW.room AND folder_id IS DISTINCT FROM NEW.folder_id;
    RETURN NULL;
END
$$;
CREATE TRIGGER room_chat_folder AFTER UPDATE OF folder_id ON croffle.session_records
    FOR EACH ROW WHEN (NEW.room IS NOT NULL AND NOT NEW.ordering AND NEW.deleted_at IS NULL
        AND NEW.folder_id IS DISTINCT FROM OLD.folder_id)
    EXECUTE FUNCTION croffle.room_chat_folder();
GRANT EXECUTE ON FUNCTION croffle.room_chat_folder() TO croffle_runtime;
