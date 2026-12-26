-- Only an engine-created host registers here. A guest's untrusted roster
-- (including its host and room IDs) never selects a local account.
CREATE TABLE croffle.people_hosts (
    room text PRIMARY KEY CHECK (room ~ '^[0-9a-f]{32}$'),
    user_id text NOT NULL REFERENCES croffle.users (id)
);
INSERT INTO croffle.people_hosts (room, user_id)
SELECT id, me FROM croffle.people_rooms WHERE origin IS NULL;

-- A non-null local_version identifies a private replica, never a network
-- host or guest. The implicit check in 0082 tied origin to the host ID.
DO $$
DECLARE
    host_check text;
BEGIN
    SELECT c.conname INTO STRICT host_check
    FROM pg_constraint c JOIN pg_attribute a
      ON a.attrelid = c.conrelid AND a.attnum = ANY(c.conkey)
    WHERE c.conrelid = 'croffle.people_rooms'::regclass AND c.contype = 'c' AND a.attname = 'me';
    EXECUTE format('ALTER TABLE croffle.people_rooms DROP CONSTRAINT %I', host_check);
END
$$;
ALTER TABLE croffle.people_rooms
    ADD COLUMN local_version bigint,
    ADD COLUMN local_policy bigint,
    ADD CHECK ((local_version IS NULL) = (local_policy IS NULL)),
    ADD CHECK (CASE WHEN local_version IS NULL THEN (origin IS NULL) = (timeline->>'host' = me)
                    ELSE origin IS NULL AND timeline->>'status' IN ('active', 'closed') END);

-- The control database orders public messages. The DM key includes both
-- human IDs and their respective bot choices, in human ID order.
CREATE TABLE croffle.local_rooms (
    id text PRIMARY KEY CHECK (id ~ '^[0-9a-f]{32}$'),
    dm text,
    timeline jsonb NOT NULL CHECK (timeline->>'id' = id),
    status text GENERATED ALWAYS AS (timeline->>'status') STORED,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE UNIQUE INDEX local_rooms_dm ON croffle.local_rooms (dm) WHERE status = 'active';

-- A durable delivery cursor per member. A crash between copying a timeline
-- and acknowledging it just replays an idempotent, version-guarded upsert.
CREATE TABLE croffle.local_members (
    room text NOT NULL REFERENCES croffle.local_rooms (id),
    user_id text NOT NULL REFERENCES croffle.users (id),
    bot_id bigint,
    version bigint NOT NULL DEFAULT 0,
    delivered bigint NOT NULL DEFAULT -1,
    policy bigint NOT NULL DEFAULT 0,
    PRIMARY KEY (room, user_id)
);
CREATE INDEX local_members_user ON croffle.local_members (user_id, room);
CREATE INDEX local_members_due ON croffle.local_members (user_id) WHERE delivered < version;

CREATE FUNCTION croffle.local_advance() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    UPDATE croffle.local_members SET version = version + 1 WHERE room = NEW.id;
    RETURN NULL;
END;
$$;
CREATE TRIGGER local_advance AFTER UPDATE OF timeline ON croffle.local_rooms
FOR EACH ROW EXECUTE FUNCTION croffle.local_advance();

-- Revocation and publication serialize on the same row. Closure is final,
-- even after resuming the account, becoming friends or sharing again.
CREATE FUNCTION croffle.local_revoke(actor text, peer text, bot bigint) RETURNS void
LANGUAGE sql AS $$
    UPDATE croffle.local_rooms r SET timeline = jsonb_set(timeline, '{status}', '"closed"')
    WHERE r.status = 'active' AND r.id IN (
        SELECT m.room FROM croffle.local_members m
        WHERE m.user_id = actor AND (bot IS NULL OR m.bot_id = bot)
          AND (peer IS NULL OR EXISTS (
              SELECT 1 FROM croffle.local_members p WHERE p.room = m.room AND p.user_id = peer
          ))
    );
$$;

CREATE FUNCTION croffle.local_access() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_TABLE_NAME = 'users' THEN
        PERFORM croffle.local_revoke(OLD.id, NULL, NULL);
    ELSIF TG_TABLE_NAME = 'friends' THEN
        PERFORM croffle.local_revoke(OLD.left_id, OLD.right_id, NULL);
    ELSIF TG_OP = 'DELETE' OR (OLD.allow_bots AND NOT NEW.allow_bots) THEN
        PERFORM croffle.local_revoke(OLD.owner_id, OLD.friend_id, OLD.bot_id);
    ELSE
        -- Invalidate answers and suggestions under the previous instructions.
        -- Only a change in delegation permission affects the friend's view.
        UPDATE croffle.local_members m SET version = version + 1, policy = policy + 1
        WHERE (m.user_id = OLD.owner_id OR
               (m.user_id = OLD.friend_id AND OLD.allow_bots <> NEW.allow_bots))
          AND m.room IN (
              SELECT a.room FROM croffle.local_members a
              JOIN croffle.local_members b ON b.room = a.room
              JOIN croffle.local_rooms r ON r.id = a.room
              WHERE a.user_id = OLD.owner_id AND a.bot_id = OLD.bot_id
                AND b.user_id = OLD.friend_id AND r.status = 'active'
              ORDER BY r.id FOR UPDATE OF r
          );
    END IF;
    RETURN NULL;
END;
$$;
CREATE TRIGGER local_suspend AFTER UPDATE OF suspended ON croffle.users
FOR EACH ROW WHEN (NEW.suspended AND NOT OLD.suspended) EXECUTE FUNCTION croffle.local_access();
CREATE TRIGGER local_unfriend AFTER DELETE ON croffle.friends
FOR EACH ROW WHEN (OLD.accepted) EXECUTE FUNCTION croffle.local_access();
CREATE TRIGGER local_grant AFTER UPDATE OR DELETE ON croffle.bot_shares
FOR EACH ROW EXECUTE FUNCTION croffle.local_access();
