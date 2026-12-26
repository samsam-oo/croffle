-- The directory keeps the entire frozen selection, including the first ID
-- still used for worker discovery. Keep closed rooms and delivery cursors.
ALTER TABLE croffle.local_members ADD COLUMN bot_ids bigint[] NOT NULL DEFAULT '{}';
UPDATE croffle.local_members SET bot_ids = ARRAY[bot_id] WHERE bot_id IS NOT NULL;
ALTER TABLE croffle.local_members ALTER COLUMN bot_ids DROP DEFAULT;

CREATE FUNCTION croffle.local_member_bots() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'UPDATE' THEN
        IF (NEW.bot_id, NEW.bot_ids) IS DISTINCT FROM (OLD.bot_id, OLD.bot_ids) THEN
            RAISE EXCEPTION 'a room keeps its bots' USING ERRCODE = '55000';
        END IF;
        RETURN NEW;
    END IF;
    -- An older writer supplies only bot_id. Never interpret an explicitly
    -- empty selection as permission to add that bot.
    IF NEW.bot_ids IS NULL THEN
        NEW.bot_ids := CASE WHEN NEW.bot_id IS NULL THEN '{}' ELSE ARRAY[NEW.bot_id] END;
    END IF;
    IF NEW.bot_id IS DISTINCT FROM NEW.bot_ids[1] OR cardinality(NEW.bot_ids) > 8
       OR NEW.bot_ids <> ARRAY(
           SELECT DISTINCT id FROM unnest(NEW.bot_ids) AS b(id) WHERE id > 0 ORDER BY id
       ) THEN
        RAISE EXCEPTION 'invalid room bot selection' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER local_member_bots BEFORE INSERT OR UPDATE OF bot_id, bot_ids ON croffle.local_members
FOR EACH ROW EXECUTE FUNCTION croffle.local_member_bots();

-- Only the owner's workspace has its instructions. Legacy and independent
-- rooms keep the scalar rules column. Apply its byte limit to each bot.
ALTER TABLE croffle.people_rooms ADD COLUMN bot_rules jsonb NOT NULL DEFAULT '{}';
CREATE FUNCTION croffle.room_bot_rules() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.local_version IS NULL OR NEW.bot_id IS NULL OR jsonb_typeof(NEW.bot_rules) <> 'object'
       OR EXISTS (
           SELECT FROM jsonb_each(NEW.bot_rules) AS rule(id, body)
           WHERE jsonb_typeof(body) <> 'string' OR octet_length(body #>> '{}') > 4096
       ) OR NEW.bot_rules - ARRAY(
           SELECT b->>'id' FROM jsonb_array_elements(NEW.timeline->'members') m
           CROSS JOIN LATERAL jsonb_array_elements(m->'bots') b
           WHERE m->>'id' = NEW.me
       ) <> '{}'::jsonb THEN
        RAISE EXCEPTION 'invalid room bot rules' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER room_bot_rules BEFORE INSERT OR UPDATE OF bot_rules ON croffle.people_rooms
FOR EACH ROW WHEN (NEW.bot_rules <> '{}'::jsonb) EXECUTE FUNCTION croffle.room_bot_rules();

-- The grant belongs to one owner, recipient and bot. Its loss closes the
-- room even when another bot of that owner still has permission.
CREATE OR REPLACE FUNCTION croffle.local_revoke(actor text, peer text, bot bigint) RETURNS void
LANGUAGE sql AS $$
    UPDATE croffle.local_rooms r SET timeline = jsonb_set(timeline, '{status}', '"closed"')
    WHERE r.status = 'active' AND r.id IN (
        SELECT m.room FROM croffle.local_members m
        WHERE m.user_id = actor AND (bot IS NULL OR bot = ANY(m.bot_ids))
          AND (peer IS NULL OR EXISTS (
              SELECT 1 FROM croffle.local_members p WHERE p.room = m.room AND p.user_id = peer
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
        -- One policy epoch invalidates in-flight answers across the room.
        -- Only a change in delegation permission affects the friend's view.
        UPDATE croffle.local_members m SET version = version + 1, policy = policy + 1
        WHERE (m.user_id = OLD.owner_id OR
               (m.user_id = OLD.friend_id AND OLD.allow_bots <> NEW.allow_bots))
          AND m.room IN (
              SELECT a.room FROM croffle.local_members a
              JOIN croffle.local_members b ON b.room = a.room
              JOIN croffle.local_rooms r ON r.id = a.room
              WHERE a.user_id = OLD.owner_id AND OLD.bot_id = ANY(a.bot_ids)
                AND b.user_id = OLD.friend_id AND r.status = 'active'
              ORDER BY r.id FOR UPDATE OF r
          );
    END IF;
    RETURN NULL;
END;
$$;

-- A person can now address their own bot. Its replies and offers, and the
-- resulting confirmed requests, share the viewer's author ID. Keep their
-- own ordinary messages and decisions out of the Inbox.
CREATE OR REPLACE FUNCTION croffle.inbox_append(room_id text, viewer text, timeline jsonb,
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
    WHERE p.room = room_id AND n > prior AND p.target = msg->>'reply_to'
      AND p.kind IN ('offer', 'request');
$$;
