-- Editing and deleting posts of friend and group chats, and reacting to them
-- (engine/src/people/edits.rs). Each is an entry of the room with a number of
-- its own: `post_edit` with the new text, `post_delete` and `post_react`. No
-- entry is ever changed. What a post says now is read from the entries after it
-- (engine/src/chat/posts.rs).
SELECT set_config('croffle.workspace', 'primary', true);

-- of_seq: the number of the post that such an entry is about, zero for all
-- others. Of one message to several bots it is the first entry.
-- deleted_by: the number of the `post_delete` that took a post away, with its
-- edits and reactions; zero while it shows. Unlike hidden_by nothing sets it
-- back, so neither undoing nor copying anything shows such a text again. It
-- is set with the entry itself when the room says already that it was deleted.
-- The constant defaults fill existing events without rewriting the table.
ALTER TABLE croffle.event_records
    ADD COLUMN of_seq bigint NOT NULL DEFAULT 0,
    ADD COLUMN deleted_by bigint NOT NULL DEFAULT 0,
    ADD CONSTRAINT events_change CHECK (
        CASE WHEN kind IN ('post_edit', 'post_delete', 'post_react')
            THEN of_seq > 0 AND of_seq < room_seq
            ELSE of_seq = 0
        END
    ),
    ADD CONSTRAINT events_deleted CHECK (
        deleted_by = 0
        OR (kind IN ('post', 'post_edit', 'post_react') AND deleted_by > room_seq)
    );

DROP TRIGGER events_append_only ON croffle.event_records;
CREATE TRIGGER events_append_only
    BEFORE UPDATE OF cursor, actor_id, kind, bot_id, session_id, approval_id, text,
            created_at_ms, image_count, call_id, file_count, reply_to, origin,
            room_seq, author, author_bot, post, workspace_id, of_seq
        OR DELETE OR TRUNCATE ON croffle.event_records
    FOR EACH STATEMENT EXECUTE FUNCTION croffle.refuse_event_mutation();

CREATE FUNCTION croffle.delete_post_once() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF OLD.deleted_by <> 0 OR NEW.deleted_by <= 0
        OR OLD.kind NOT IN ('post', 'post_edit', 'post_react')
    THEN
        RAISE EXCEPTION 'a post is deleted once and for good' USING ERRCODE = '42501';
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER events_deleted_once BEFORE UPDATE OF deleted_by ON croffle.event_records
    FOR EACH ROW EXECUTE FUNCTION croffle.delete_post_once();
GRANT EXECUTE ON FUNCTION croffle.delete_post_once() TO croffle_runtime;

CREATE OR REPLACE VIEW croffle.events WITH (security_invoker = true) AS
SELECT cursor, actor_id, kind, bot_id, session_id, approval_id, text, created_at_ms,
       image_count, call_id, file_count, reply_to, origin
FROM croffle.event_records WHERE hidden_by = 0 AND room_seq = 0 AND deleted_by = 0;
CREATE OR REPLACE VIEW croffle.chat_events WITH (security_invoker = true) AS
SELECT cursor, actor_id, kind, bot_id, session_id, approval_id, text, created_at_ms,
       image_count, call_id, file_count, reply_to, origin, room_seq, author, author_bot, post,
       of_seq
FROM croffle.event_records WHERE hidden_by = 0 AND deleted_by = 0;
-- Where a deleted post was, for "Deleted message" in its place. It has no text
-- and does not say what came with it or what it replied to.
CREATE VIEW croffle.deleted_posts WITH (security_invoker = true) AS
SELECT cursor, actor_id, kind, bot_id, session_id, approval_id, ''::text AS text, created_at_ms,
       0 AS image_count, call_id, 0 AS file_count, reply_to, room_seq, author, author_bot,
       (post - 'files' - 'quote') || '{"deleted": true}' AS post
FROM croffle.event_records WHERE deleted_by > 0 AND kind = 'post';
GRANT SELECT ON croffle.deleted_posts TO croffle_runtime;

CREATE INDEX events_changes ON croffle.event_records (workspace_id, session_id, of_seq, room_seq)
    WHERE of_seq > 0;
CREATE INDEX events_deleted_posts ON croffle.event_records (workspace_id, session_id, cursor)
    WHERE deleted_by > 0 AND kind = 'post';
-- Search reads edits beside events_posts and events_post_trgm.
CREATE INDEX events_edits ON croffle.event_records (workspace_id, cursor) WHERE kind = 'post_edit';
CREATE INDEX events_edit_trgm ON croffle.event_records
    USING gin (croffle.import_words(text) gin_trgm_ops) WHERE kind = 'post_edit';

-- The place of the last entry that is a post, or zero: what changes a post is
-- no activity of its chat.
CREATE FUNCTION croffle.last_post(timeline jsonb) RETURNS bigint
LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT
RETURN (
    SELECT coalesce(max(n), 0)
    FROM jsonb_array_elements(timeline->'messages') WITH ORDINALITY AS m (msg, n)
    WHERE msg->>'kind' NOT IN ('edit', 'delete', 'react')
);
GRANT EXECUTE ON FUNCTION croffle.last_post(jsonb) TO croffle_runtime;

-- The first question that was not deleted, as it reads now.
CREATE OR REPLACE FUNCTION croffle.asked_title(timeline jsonb) RETURNS text
LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT
RETURN coalesce(
    CASE WHEN timeline @> '{"direct": true}'
            AND NOT timeline @> '{"messages": [{"kind": "note"}]}'
        THEN nullif(btrim(left(regexp_replace(CASE
            WHEN NOT timeline @> '{"messages": [{"kind": "edit"}]}'
                AND NOT timeline @> '{"messages": [{"kind": "delete"}]}'
            THEN timeline->'messages'->0->>'text'
            ELSE (
                WITH m AS MATERIALIZED (
                    SELECT msg, n FROM jsonb_array_elements(timeline->'messages')
                        WITH ORDINALITY AS e (msg, n)
                ), first AS (
                    SELECT q.msg FROM m q
                    WHERE q.msg->>'kind' = 'message' AND NOT EXISTS (
                        SELECT 1 FROM m d JOIN m t ON t.msg->>'id' = d.msg->>'of'
                        WHERE d.msg->>'kind' = 'delete' AND (t.msg->>'id' = q.msg->>'id'
                            OR t.msg->>'batch' = q.msg->>'batch'))
                    ORDER BY q.n LIMIT 1
                )
                SELECT coalesce((
                    SELECT c.msg->>'text' FROM m c
                    WHERE c.msg->>'kind' = 'edit' AND c.msg->>'of' = first.msg->>'id'
                    ORDER BY c.n DESC LIMIT 1
                ), first.msg->>'text') FROM first
            ) END, '\s+', ' ', 'g'), 80)), '') END,
    timeline->>'title');

-- A deleted question is answered no more: its bot's claim, answer, draft and
-- the owner's review go, and nobody is asked about the offer made to it.
-- Runs after inbox_receive, which knows nothing of deleting.
CREATE FUNCTION croffle.room_posts_deleted() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    prior integer := 0;
    gone text[];
BEGIN
    IF TG_OP = 'UPDATE' THEN
        prior := jsonb_array_length(OLD.timeline->'messages');
    END IF;
    SELECT array_agg(msg->>'of') INTO gone
    FROM jsonb_array_elements(NEW.timeline->'messages') WITH ORDINALITY AS m (msg, n)
    WHERE n > prior AND msg->>'kind' = 'delete';
    IF gone IS NULL THEN
        RETURN NULL;
    END IF;
    WITH m AS MATERIALIZED (
        SELECT msg->>'id' AS id, msg->>'batch' AS batch, msg->>'reply_to' AS parent
        FROM jsonb_array_elements(NEW.timeline->'messages') AS e (msg)
    )
    SELECT array_agg(id) || gone INTO gone FROM m
    WHERE batch IN (SELECT t.batch FROM m t WHERE t.id = ANY (gone));
    DELETE FROM croffle.people_requests WHERE room = NEW.id AND question_id = ANY (gone);
    WITH RECURSIVE chain AS (
        SELECT unnest(gone) AS id
        UNION
        SELECT msg->>'id' FROM jsonb_array_elements(NEW.timeline->'messages') AS e (msg)
        JOIN chain ON msg->>'reply_to' = chain.id
    )
    DELETE FROM croffle.inbox_posts p USING chain
    WHERE p.room = NEW.id AND p.target = chain.id
        AND (p.kind IN ('offer', 'request') OR p.target = ANY (gone));
    RETURN NULL;
END
$$;
CREATE TRIGGER room_posts_deleted AFTER INSERT OR UPDATE OF timeline ON croffle.people_rooms
    FOR EACH ROW WHEN (NEW.local_version IS NOT NULL)
    EXECUTE FUNCTION croffle.room_posts_deleted();
GRANT EXECUTE ON FUNCTION croffle.room_posts_deleted() TO croffle_runtime;
