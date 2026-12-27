-- Only the gaps in Friends access. Neither end can be outside the room.
-- Expansion replaces seats in one statement, so keep these references when
-- the same member returns with a longer selection.
CREATE TABLE croffle.local_bot_access (
    room text NOT NULL,
    owner_id text COLLATE "C" NOT NULL,
    bot_id bigint NOT NULL CHECK (bot_id > 0),
    friend_id text COLLATE "C" NOT NULL CHECK (friend_id <> owner_id),
    PRIMARY KEY (room, owner_id, bot_id, friend_id),
    FOREIGN KEY (room, owner_id) REFERENCES croffle.local_members (room, user_id),
    FOREIGN KEY (room, friend_id) REFERENCES croffle.local_members (room, user_id)
);
CREATE INDEX local_bot_access_pair ON croffle.local_bot_access (owner_id, bot_id, friend_id);

-- NULL scope means standing grants only. A room never confers delegation,
-- and its frozen labels belong to the timeline, not the directory.
CREATE FUNCTION croffle.local_grants(scope text)
RETURNS TABLE (owner_id text, bot_id bigint, friend_id text, bot_name text, rules text)
LANGUAGE sql STABLE AS $$
    SELECT s.owner_id, s.bot_id, s.friend_id, s.bot_name, s.rules FROM croffle.bot_shares s
    UNION ALL
    SELECT a.owner_id, a.bot_id, a.friend_id, NULL, '' FROM croffle.local_bot_access a
    WHERE a.room = scope;
$$;

-- A later explicit share replaces any room-only access for this exact pair.
-- Serialize with publication just like an edit: invalidate work under the
-- old instructions and refresh the recipient if delegation became available.
-- The existing update/delete triggers handle all later edits and revocation.
CREATE FUNCTION croffle.local_share() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    WITH replaced AS (
        DELETE FROM croffle.local_bot_access
        WHERE owner_id = NEW.owner_id AND bot_id = NEW.bot_id AND friend_id = NEW.friend_id
        RETURNING room
    )
    UPDATE croffle.local_members m SET version = version + 1, policy = policy + 1
    WHERE (m.user_id = NEW.owner_id OR (m.user_id = NEW.friend_id AND NEW.allow_bots))
      AND m.room IN (
          SELECT r.id FROM croffle.local_rooms r JOIN replaced a ON a.room = r.id
          WHERE r.status = 'active' ORDER BY r.id FOR UPDATE OF r
      );
    RETURN NULL;
END;
$$;
CREATE TRIGGER local_share AFTER INSERT ON croffle.bot_shares
FOR EACH ROW EXECUTE FUNCTION croffle.local_share();
