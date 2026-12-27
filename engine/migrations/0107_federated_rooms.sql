-- NULL means this directory orders the room. A workspace replica remains a
-- local delivery, never a bearer-key guest of the invitation exchange.
ALTER TABLE croffle.local_rooms ADD COLUMN origin text;

-- Freeze a leaver's final delivery in the same transaction as departure.
-- Delivery can be delayed, including across another expansion or restart.
ALTER TABLE croffle.local_members
    ADD COLUMN departure jsonb,
    ADD COLUMN departed boolean GENERATED ALWAYS AS (departure IS NOT NULL) STORED;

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
                         THEN jsonb_set(NEW.timeline, '{status}', '"closed"') END
    WHERE room = NEW.id AND NOT departed;
    IF leaving IS NOT NULL THEN
        DELETE FROM croffle.local_bot_access WHERE room = NEW.id
          AND (owner_id = ANY(leaving) OR friend_id = ANY(leaving));
    END IF;
    RETURN NULL;
END
$$;

-- A requester who has left can no longer approve an offer or receive a
-- decision. Remove those open actions after indexing the final delivery;
-- old questions and already published answers stay in the transcript.
CREATE FUNCTION croffle.local_finish_requests() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    former text[];
BEGIN
    IF TG_OP = 'UPDATE' AND OLD.timeline->'members' = NEW.timeline->'members' THEN
        RETURN NULL;
    END IF;
    SELECT array_agg(person->>'id') INTO former
    FROM jsonb_array_elements(NEW.timeline->'members') person WHERE person ? 'left_after';
    IF former IS NOT NULL THEN
        DELETE FROM croffle.people_requests
        WHERE room = NEW.id AND question->>'author' = ANY(former);
        DELETE FROM croffle.inbox_posts
        WHERE room = NEW.id AND kind IN ('offer', 'request')
          AND NEW.timeline->'messages'->pos->>'author' = ANY(former);
    END IF;
    RETURN NULL;
END
$$;
CREATE TRIGGER local_finish_requests AFTER INSERT OR UPDATE OF timeline ON croffle.people_rooms
    FOR EACH ROW WHEN (NEW.local_version IS NOT NULL) EXECUTE FUNCTION croffle.local_finish_requests();

-- Every domain knows the relationships touching its own users. A third
-- domain must neither invent nor require copies of remote-to-remote grants.
CREATE FUNCTION croffle.room_pairs(members text[])
RETURNS TABLE (owner_id text, friend_id text) LANGUAGE sql STABLE AS $$
    SELECT a.id, b.id FROM unnest(members) a(id) CROSS JOIN unnest(members) b(id)
    WHERE a.id <> b.id AND EXISTS (
        SELECT FROM croffle.users u WHERE u.id = a.id OR u.id = b.id
    );
$$;

-- A former member's access cannot control the remaining conversation.
CREATE OR REPLACE FUNCTION croffle.local_revoke(actor text, peer text, bot bigint) RETURNS void
LANGUAGE sql AS $$
    UPDATE croffle.local_rooms r SET timeline = jsonb_set(timeline, '{status}', '"closed"')
    WHERE r.status = 'active' AND r.id IN (
        SELECT m.room FROM croffle.local_members m
        WHERE m.user_id = actor AND NOT m.departed AND (bot IS NULL OR bot = ANY(m.bot_ids))
          AND (peer IS NULL OR EXISTS (
              SELECT FROM croffle.local_members p WHERE p.room = m.room AND p.user_id = peer AND NOT p.departed
          ))
    );
$$;

CREATE OR REPLACE FUNCTION croffle.local_access() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_TABLE_NAME = 'users' THEN
        PERFORM croffle.local_revoke(OLD.id, NULL, NULL);
    ELSIF TG_TABLE_NAME = 'friends' THEN
        PERFORM croffle.local_revoke(OLD.left_id, OLD.right_id, NULL);
    ELSIF TG_OP = 'DELETE' OR (OLD.allow_bots AND NOT NEW.allow_bots) THEN
        PERFORM croffle.local_revoke(OLD.owner_id, OLD.friend_id, OLD.bot_id);
    ELSE
        UPDATE croffle.local_members m SET version = version + 1, policy = policy + 1
        WHERE (m.user_id = OLD.owner_id OR
               (m.user_id = OLD.friend_id AND OLD.allow_bots <> NEW.allow_bots))
          AND m.room IN (
              SELECT a.room FROM croffle.local_members a
              JOIN croffle.local_members b ON b.room = a.room
              JOIN croffle.local_rooms r ON r.id = a.room
              WHERE a.user_id = OLD.owner_id AND OLD.bot_id = ANY(a.bot_ids)
                AND b.user_id = OLD.friend_id AND r.status = 'active'
                AND NOT a.departed AND NOT b.departed
              ORDER BY r.id FOR UPDATE OF r
          );
    END IF;
    RETURN NULL;
END;
$$;
