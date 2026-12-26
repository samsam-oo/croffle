-- Re-requesting after a rejection is a new occurrence, even for the same
-- pair. Do not expose a directory-wide sequence to recipients.
ALTER TABLE croffle.friends
    ADD COLUMN request_id text NOT NULL DEFAULT replace(gen_random_uuid()::text, '-', ''),
    ADD COLUMN requested_at timestamptz NOT NULL DEFAULT clock_timestamp();

-- Room messages are immutable and ordered, but the exchange has no clock.
-- Record arrival at this workspace, not a time supplied by a peer. Keep just
-- enough to group candidates before fetching the latest public excerpt.
CREATE TABLE croffle.inbox_posts (
    room text NOT NULL REFERENCES croffle.people_rooms (id) ON DELETE CASCADE,
    target text NOT NULL,
    pos integer NOT NULL,
    kind text NOT NULL,
    mentions text[] NOT NULL,
    received_at timestamptz NOT NULL,
    PRIMARY KEY (room, target)
);
CREATE INDEX inbox_posts_recent ON croffle.inbox_posts (received_at)
    WHERE kind IN ('reply', 'group');
CREATE INDEX inbox_active_rooms ON croffle.people_rooms (me, id) INCLUDE (version)
    WHERE status = 'active';
CREATE INDEX inbox_pending_requests ON croffle.people_requests (room, confirmation)
    WHERE confirmation IS NOT NULL AND decision IS NULL;

-- A public confirmation is only a candidate. The private request recorded
-- by the answering worker is still required when reading the Inbox.
CREATE FUNCTION croffle.inbox_append(room_id text, viewer text, timeline jsonb,
                                     prior integer, received timestamptz) RETURNS void
LANGUAGE sql AS $$
    WITH posts AS MATERIALIZED (
        SELECT msg->>'id' AS id, msg->>'author' AS author, msg->>'kind' AS kind,
               msg->>'reply_to' AS parent, msg, (n - 1)::integer AS pos
        FROM jsonb_array_elements(timeline->'messages') WITH ORDINALITY AS m(msg, n)
    ), candidates AS (
        SELECT p.id, p.pos,
               CASE WHEN p.kind = 'offer' THEN 'offer'
                    WHEN p.kind = 'confirm' THEN 'request'
                    WHEN p.kind = 'message' AND jsonb_array_length(timeline->'members') > 2
                        THEN 'group'
                    ELSE 'reply' END AS kind,
               ARRAY(SELECT lower(handle[1]) FROM regexp_matches(
                   CASE WHEN p.kind = 'message' THEN p.msg->>'text' END COLLATE "C",
                   '(?<![a-zA-Z0-9_@])@([a-zA-Z0-9_]{3,32})(?![a-zA-Z0-9_])', 'g'
               ) AS handle) AS mentions
        FROM posts p LEFT JOIN posts parent ON parent.id = p.parent
        WHERE p.pos >= prior AND p.author <> viewer AND (
            (p.kind = 'message' AND p.msg->>'target' IS NULL AND p.msg->>'via_bot' = 'false')
            OR (p.kind IN ('reply', 'decision', 'offer', 'confirm') AND parent.author = viewer)
        )
    )
    INSERT INTO croffle.inbox_posts (room, target, pos, kind, mentions, received_at)
    SELECT room_id, id, pos, kind, mentions, received FROM candidates
    WHERE kind <> 'group' OR cardinality(mentions) > 0;

    -- A guest can receive the offer and its resolution in the same snapshot.
    DELETE FROM croffle.inbox_posts p USING
        jsonb_array_elements(timeline->'messages') WITH ORDINALITY AS m(msg, n)
    WHERE p.room = room_id AND n > prior AND p.target = msg->>'reply_to'
      AND p.kind IN ('offer', 'request');
$$;

-- The room creation time is a conservative lower bound for undated history.
-- Old pending actions remain eligible regardless of their age.
SELECT croffle.inbox_append(id, me, timeline, 0, created_at)
FROM croffle.people_rooms WHERE status = 'active' AND version >= 100;

CREATE FUNCTION croffle.inbox_receive() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    prior integer := 0;
BEGIN
    IF TG_OP = 'UPDATE' THEN
        prior := OLD.version / 100;
    END IF;
    IF NEW.status = 'closed' THEN
        DELETE FROM croffle.inbox_posts WHERE room = NEW.id;
    ELSIF NEW.version / 100 > prior THEN
        PERFORM croffle.inbox_append(NEW.id, NEW.me, NEW.timeline, prior, clock_timestamp());
    END IF;
    RETURN NULL;
END
$$;
CREATE TRIGGER inbox_receive AFTER INSERT OR UPDATE OF timeline ON croffle.people_rooms
    FOR EACH ROW EXECUTE FUNCTION croffle.inbox_receive();
