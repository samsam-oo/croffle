-- People who come back to a friend or group chat, and more than eight of them.
-- A member of a room's document has the memberships that ended before in
-- `earlier`; engine/src/people/policy.rs checks them.
SELECT set_config('croffle.workspace', 'primary', true);

-- What was open when someone left stays closed when they are back, also for a
-- copy that never saw them leave. Whoever is back themselves reads what they
-- missed as history: no alert, nothing unread. Their chat, which closed when
-- they left, is in the list again as it was.
CREATE FUNCTION croffle.room_rejoined() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    former jsonb;
    back bigint;
BEGIN
    SELECT jsonb_object_agg(m->>'id', (m->>'joined_after')::bigint) INTO former
    FROM jsonb_array_elements(NEW.timeline->'members') m WHERE m ? 'earlier';
    IF former IS NULL THEN
        RETURN NULL;
    END IF;
    DELETE FROM croffle.people_requests p
    USING jsonb_array_elements(NEW.timeline->'messages') WITH ORDINALITY AS q (msg, n)
    WHERE p.room = NEW.id AND q.msg->>'id' = p.question_id
        AND q.n <= greatest((former->>(p.question->>'author'))::bigint, (former->>NEW.me)::bigint);
    DELETE FROM croffle.inbox_posts p
    WHERE p.room = NEW.id AND p.kind IN ('offer', 'request')
        AND p.pos < (former->>(NEW.timeline->'messages'->p.pos->>'author'))::bigint;
    SELECT (former->>NEW.me)::bigint INTO back
    FROM jsonb_array_elements(NEW.timeline->'members') m
    LEFT JOIN jsonb_array_elements(OLD.timeline->'members') o ON o->>'id' = NEW.me
    WHERE m->>'id' = NEW.me AND jsonb_array_length(coalesce(m->'earlier', '[]'))
        > jsonb_array_length(coalesce(o->'earlier', '[]'));
    IF back IS NOT NULL THEN
        DELETE FROM croffle.inbox_posts WHERE room = NEW.id AND pos < back;
        UPDATE croffle.session_records s SET history_end = back, archived = false, hidden = false,
            folder_id = CASE WHEN NOT EXISTS (
                SELECT 1 FROM croffle.archived_chat_folders f WHERE f.id = s.folder_id)
                THEN s.folder_id END
        WHERE s.room = NEW.id AND NOT s.ordering AND s.deleted_at IS NULL;
    END IF;
    RETURN NULL;
END
$$;
-- After inbox_receive, which takes everything new for news.
CREATE TRIGGER room_rejoined AFTER UPDATE OF timeline ON croffle.people_rooms
    FOR EACH ROW WHEN (NEW.local_version IS NOT NULL
        AND NEW.timeline->'members' IS DISTINCT FROM OLD.timeline->'members')
    EXECUTE FUNCTION croffle.room_rejoined();
GRANT EXECUTE ON FUNCTION croffle.room_rejoined() TO croffle_runtime;

-- Every post asks this of all pairs of the room. Looks each person up once.
CREATE OR REPLACE FUNCTION croffle.room_pairs(members text[])
RETURNS TABLE (owner_id text, friend_id text) LANGUAGE sql STABLE AS $$
    WITH here AS MATERIALIZED (SELECT u.id FROM croffle.users u WHERE u.id = ANY (members))
    SELECT a.id, b.id FROM unnest(members) a(id) CROSS JOIN unnest(members) b(id)
    WHERE a.id <> b.id
        AND (a.id IN (SELECT id FROM here) OR b.id IN (SELECT id FROM here));
$$;

-- The number of posts was read from people_rooms.version, whose other digits
-- overflow with ten people: a mention in the next posts was then passed over.
-- There is a time for each post, which needs no look at the document.
CREATE OR REPLACE FUNCTION croffle.inbox_receive() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    prior integer := 0;
BEGIN
    IF TG_OP = 'UPDATE' THEN
        prior := cardinality(OLD.sent_at);
    END IF;
    IF NEW.status = 'closed' THEN
        DELETE FROM croffle.inbox_posts WHERE room = NEW.id;
    ELSIF cardinality(NEW.sent_at) > prior THEN
        PERFORM croffle.inbox_append(NEW.id, NEW.me, NEW.timeline, prior, clock_timestamp());
    END IF;
    RETURN NULL;
END
$$;
