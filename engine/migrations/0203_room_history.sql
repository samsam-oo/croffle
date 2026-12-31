-- Long friend and group chats. A post rewrote and scanned the whole history of
-- its room, in the directory and in the copy of every participant. Now the
-- document has two parts:
--
-- timeline: the document as before, with the latest messages only.
-- past: those before them, which only change when bots get their numbers.
-- past_count: how many these are, so that a place in the room needs no look.
--
-- The whole is room_document(timeline, past). Rooms of invitation codes keep
-- everything in timeline, as do short ones. One that is long already is parted
-- with its next post.
SELECT set_config('croffle.workspace', 'primary', true);

ALTER TABLE croffle.local_rooms
    ADD COLUMN past jsonb NOT NULL DEFAULT '[]',
    ADD COLUMN past_count integer NOT NULL DEFAULT 0 CHECK (past_count >= 0);
ALTER TABLE croffle.people_rooms
    ADD COLUMN past jsonb NOT NULL DEFAULT '[]',
    ADD COLUMN past_count integer NOT NULL DEFAULT 0 CHECK (past_count >= 0);

CREATE FUNCTION croffle.room_document(timeline jsonb, past jsonb) RETURNS jsonb
LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT
RETURN CASE WHEN jsonb_array_length(past) = 0 THEN timeline
    ELSE jsonb_set(timeline, '{messages}', past || (timeline->'messages')) END;

-- The messages after number `after`. Opens the past only when they start there.
CREATE FUNCTION croffle.room_messages(timeline jsonb, past jsonb, past_count integer, after bigint)
RETURNS TABLE (n bigint, msg jsonb) LANGUAGE sql IMMUTABLE PARALLEL SAFE AS $$
    SELECT e.n, e.msg
    FROM jsonb_array_elements(CASE WHEN after < past_count THEN past ELSE '[]' END)
        WITH ORDINALITY AS e (msg, n) WHERE e.n > after
    UNION ALL
    SELECT past_count + e.n, e.msg
    FROM jsonb_array_elements(timeline->'messages') WITH ORDINALITY AS e (msg, n)
    WHERE past_count + e.n > after;
$$;

-- The number of the last message that is no change of another one, or zero.
CREATE FUNCTION croffle.room_last_post(timeline jsonb, past jsonb, past_count integer)
RETURNS bigint LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT
RETURN CASE WHEN croffle.last_post(timeline) > 0 THEN past_count + croffle.last_post(timeline)
    ELSE croffle.last_post(croffle.room_document(timeline, past)) END;

-- Every so many messages all but the latest move to the past, never a part of
-- one message to several bots.
CREATE FUNCTION croffle.room_past() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    messages jsonb := NEW.timeline->'messages';
    cut integer := jsonb_array_length(messages) - 64;
BEGIN
    IF cut < 128 THEN
        RETURN NEW;
    END IF;
    WHILE cut > 0 AND messages->cut->>'batch' = messages->(cut - 1)->>'batch' LOOP
        cut := cut - 1;
    END LOOP;
    SELECT NEW.past || coalesce(jsonb_agg(msg ORDER BY n) FILTER (WHERE n <= cut), '[]'),
        jsonb_set(NEW.timeline, '{messages}',
            coalesce(jsonb_agg(msg ORDER BY n) FILTER (WHERE n > cut), '[]'))
    INTO NEW.past, NEW.timeline
    FROM jsonb_array_elements(messages) WITH ORDINALITY AS e (msg, n);
    NEW.past_count := NEW.past_count + cut;
    RETURN NEW;
END
$$;

-- What was derived from the number of messages in the timeline.
DO $$
DECLARE
    old record;
BEGIN
    FOR old IN
        SELECT conrelid::regclass AS relation, conname FROM pg_constraint
        WHERE conrelid IN ('croffle.local_rooms'::regclass, 'croffle.people_rooms'::regclass)
            AND contype = 'c' AND pg_get_constraintdef(oid) LIKE '%cardinality(sent_at)%'
    LOOP
        EXECUTE format('ALTER TABLE %s DROP CONSTRAINT %I', old.relation, old.conname);
    END LOOP;
END
$$;
ALTER TABLE croffle.local_rooms ADD CONSTRAINT local_rooms_times
    CHECK (cardinality(sent_at) = past_count + jsonb_array_length(timeline->'messages'));
ALTER TABLE croffle.people_rooms ADD CONSTRAINT people_rooms_times
    CHECK (cardinality(sent_at) = past_count + jsonb_array_length(timeline->'messages'));

DROP INDEX croffle.inbox_active_rooms;
ALTER TABLE croffle.people_rooms DROP COLUMN version;
ALTER TABLE croffle.people_rooms ADD COLUMN version integer GENERATED ALWAYS AS (
    100 * (past_count + jsonb_array_length(timeline->'messages'))
    + 10 * jsonb_array_length(timeline->'members')
    + CASE timeline->>'status' WHEN 'open' THEN 0 WHEN 'active' THEN 1 ELSE 2 END
) STORED;
CREATE INDEX inbox_active_rooms ON croffle.people_rooms (me, id) INCLUDE (version, direct_owner)
    WHERE status = 'active';

CREATE OR REPLACE FUNCTION croffle.room_last_seq() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.last_seq := NEW.past_count + jsonb_array_length(NEW.timeline->'messages');
    RETURN NEW;
END
$$;

CREATE OR REPLACE FUNCTION croffle.room_times() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    prior bigint[] := '{}';
    arrived bigint := 0;
BEGIN
    IF TG_OP = 'UPDATE' THEN
        prior := OLD.sent_at;
        arrived := floor(extract(epoch FROM clock_timestamp()) * 1000);
    END IF;
    NEW.sent_at := prior || array_fill(arrived, ARRAY[
        NEW.past_count + jsonb_array_length(NEW.timeline->'messages') - cardinality(prior)]);
    RETURN NEW;
END
$$;

CREATE TRIGGER room_past BEFORE INSERT OR UPDATE OF timeline ON croffle.local_rooms
    FOR EACH ROW EXECUTE FUNCTION croffle.room_past();
CREATE TRIGGER room_past BEFORE INSERT OR UPDATE OF timeline ON croffle.people_rooms
    FOR EACH ROW WHEN (NEW.local_version IS NOT NULL) EXECUTE FUNCTION croffle.room_past();

-- As before, but whoever leaves keeps the whole.
CREATE OR REPLACE FUNCTION croffle.local_advance() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    leaving text[];
BEGIN
    IF NEW.timeline->'members' IS DISTINCT FROM OLD.timeline->'members' THEN
        SELECT array_agg(m.user_id) INTO leaving
        FROM croffle.local_members m
        JOIN jsonb_array_elements(NEW.timeline->'members') person ON person->>'id' = m.user_id
        WHERE m.room = NEW.id AND NOT m.departed AND person ? 'left_after';
    END IF;
    UPDATE croffle.local_members SET version = version + 1,
        policy = policy + (leaving IS NOT NULL)::int,
        departure = CASE WHEN user_id = ANY(leaving)
                         THEN jsonb_set(croffle.room_document(NEW.timeline, NEW.past),
                                        '{status}', '"closed"') END
    WHERE room = NEW.id AND NOT departed;
    IF leaving IS NOT NULL THEN
        DELETE FROM croffle.local_bot_access WHERE room = NEW.id
          AND (owner_id = ANY(leaving) OR friend_id = ANY(leaving));
    END IF;
    RETURN NULL;
END
$$;

-- `timeline` begins after the first `base` messages of the room, and has every
-- one that a message from place `prior` on answers.
DROP FUNCTION croffle.inbox_append(text, text, jsonb, integer, timestamptz);
CREATE FUNCTION croffle.inbox_append(room_id text, viewer text, timeline jsonb, base integer,
                                     prior integer, received timestamptz) RETURNS void
LANGUAGE sql AS $$
    WITH posts AS MATERIALIZED (
        SELECT msg->>'id' AS id, msg->>'author' AS author, msg->>'kind' AS kind,
               msg->>'reply_to' AS parent, msg, base + (n - 1)::integer AS pos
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
        WHERE p.pos >= prior AND (
            (p.kind = 'message' AND p.author <> viewer
                AND p.msg->>'target' IS NULL AND p.msg->>'via_bot' = 'false')
            OR (p.kind IN ('reply', 'offer', 'confirm') AND parent.author = viewer)
            OR (p.kind = 'decision' AND p.author <> viewer AND parent.author = viewer)
        )
    )
    INSERT INTO croffle.inbox_posts (room, target, pos, kind, mentions, received_at)
    SELECT room_id, id, pos, kind, mentions, received FROM candidates
    WHERE kind <> 'group' OR cardinality(mentions) > 0;

    DELETE FROM croffle.inbox_posts p USING
        jsonb_array_elements(timeline->'messages') WITH ORDINALITY AS m(msg, n)
    WHERE p.room = room_id AND base + n > prior AND p.target = msg->>'reply_to'
      AND p.kind IN ('offer', 'request');
$$;

CREATE OR REPLACE FUNCTION croffle.inbox_receive() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    prior integer := 0;
    base integer := NEW.past_count;
    document jsonb := NEW.timeline;
BEGIN
    IF TG_OP = 'UPDATE' THEN
        prior := cardinality(OLD.sent_at);
    END IF;
    IF NEW.status = 'closed' THEN
        DELETE FROM croffle.inbox_posts WHERE room = NEW.id;
    ELSIF cardinality(NEW.sent_at) > prior THEN
        IF base > 0 AND (prior < base OR EXISTS (
            SELECT FROM jsonb_array_elements(NEW.timeline->'messages') WITH ORDINALITY AS e (msg, n)
            WHERE base + n > prior AND msg->>'reply_to' IS NOT NULL
                AND NOT NEW.timeline->'messages' @>
                    jsonb_build_array(jsonb_build_object('id', msg->'reply_to'))
        )) THEN
            document := croffle.room_document(NEW.timeline, NEW.past);
            base := 0;
        END IF;
        PERFORM croffle.inbox_append(NEW.id, NEW.me, document, base, prior, clock_timestamp());
    END IF;
    RETURN NULL;
END
$$;

CREATE OR REPLACE FUNCTION croffle.local_finish_requests() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    former text[];
    messages jsonb;
BEGIN
    IF TG_OP = 'UPDATE' AND OLD.timeline->'members' = NEW.timeline->'members' THEN
        RETURN NULL;
    END IF;
    SELECT array_agg(person->>'id') INTO former
    FROM jsonb_array_elements(NEW.timeline->'members') person WHERE person ? 'left_after';
    IF former IS NOT NULL THEN
        messages := croffle.room_document(NEW.timeline, NEW.past)->'messages';
        DELETE FROM croffle.people_requests
        WHERE room = NEW.id AND question->>'author' = ANY(former);
        DELETE FROM croffle.inbox_posts
        WHERE room = NEW.id AND kind IN ('offer', 'request')
          AND messages->pos->>'author' = ANY(former);
    END IF;
    RETURN NULL;
END
$$;
GRANT EXECUTE ON FUNCTION croffle.room_document(jsonb, jsonb),
    croffle.room_messages(jsonb, jsonb, integer, bigint),
    croffle.room_last_post(jsonb, jsonb, integer), croffle.room_past(),
    croffle.inbox_append(text, text, jsonb, integer, integer, timestamptz) TO croffle_runtime;

CREATE OR REPLACE FUNCTION croffle.room_posts_deleted() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    prior integer := 0;
    gone text[];
    messages jsonb;
BEGIN
    IF TG_OP = 'UPDATE' THEN
        prior := cardinality(OLD.sent_at);
    END IF;
    SELECT array_agg(msg->>'of') INTO gone
    FROM croffle.room_messages(NEW.timeline, NEW.past, NEW.past_count, prior)
    WHERE msg->>'kind' = 'delete';
    IF gone IS NULL THEN
        RETURN NULL;
    END IF;
    messages := croffle.room_document(NEW.timeline, NEW.past)->'messages';
    WITH m AS MATERIALIZED (
        SELECT msg->>'id' AS id, msg->>'batch' AS batch
        FROM jsonb_array_elements(messages) AS e (msg)
    )
    SELECT array_agg(id) || gone INTO gone FROM m
    WHERE batch IN (SELECT t.batch FROM m t WHERE t.id = ANY (gone));
    DELETE FROM croffle.people_requests WHERE room = NEW.id AND question_id = ANY (gone);
    WITH RECURSIVE chain AS (
        SELECT unnest(gone) AS id
        UNION
        SELECT msg->>'id' FROM jsonb_array_elements(messages) AS e (msg)
        JOIN chain ON msg->>'reply_to' = chain.id
    )
    DELETE FROM croffle.inbox_posts p USING chain
    WHERE p.room = NEW.id AND p.target = chain.id
        AND (p.kind IN ('offer', 'request') OR p.target = ANY (gone));
    RETURN NULL;
END
$$;

CREATE OR REPLACE FUNCTION croffle.room_rejoined() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    former jsonb;
    messages jsonb;
    back bigint;
BEGIN
    SELECT jsonb_object_agg(m->>'id', (m->>'joined_after')::bigint) INTO former
    FROM jsonb_array_elements(NEW.timeline->'members') m WHERE m ? 'earlier';
    IF former IS NULL THEN
        RETURN NULL;
    END IF;
    messages := croffle.room_document(NEW.timeline, NEW.past)->'messages';
    DELETE FROM croffle.people_requests p
    USING jsonb_array_elements(messages) WITH ORDINALITY AS q (msg, n)
    WHERE p.room = NEW.id AND q.msg->>'id' = p.question_id
        AND q.n <= greatest((former->>(p.question->>'author'))::bigint, (former->>NEW.me)::bigint);
    DELETE FROM croffle.inbox_posts p
    WHERE p.room = NEW.id AND p.kind IN ('offer', 'request')
        AND p.pos < (former->>(messages->p.pos->>'author'))::bigint;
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
