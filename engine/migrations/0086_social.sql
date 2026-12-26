ALTER TABLE croffle.users ADD COLUMN revision bigint NOT NULL DEFAULT 0;

-- Polling the directory need not read every avatar. This also covers a
-- display name changed through the independent room API.
CREATE FUNCTION croffle.revise_user() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.id, NEW.route, NEW.is_primary, NEW.invited_by)
        IS DISTINCT FROM (OLD.id, OLD.route, OLD.is_primary, OLD.invited_by) THEN
        RAISE EXCEPTION 'account identity is immutable';
    END IF;
    NEW.revision := OLD.revision + 1;
    RETURN NEW;
END
$$;
CREATE TRIGGER users_revise BEFORE UPDATE ON croffle.users
    FOR EACH ROW EXECUTE FUNCTION croffle.revise_user();

-- One request or accepted friendship per unordered pair. Writers lock both
-- users in ID order before changing a relationship, even when no edge exists.
CREATE TABLE croffle.friends (
    left_id text COLLATE "C" NOT NULL REFERENCES croffle.users (id),
    right_id text COLLATE "C" NOT NULL REFERENCES croffle.users (id),
    requested_by text NOT NULL CHECK (requested_by IN (left_id, right_id)),
    accepted boolean NOT NULL DEFAULT false,
    PRIMARY KEY (left_id, right_id),
    CHECK (left_id < right_id)
);
CREATE INDEX friends_right ON croffle.friends (right_id);

CREATE TABLE croffle.blocks (
    owner_id text NOT NULL REFERENCES croffle.users (id),
    blocked_id text NOT NULL REFERENCES croffle.users (id),
    PRIMARY KEY (owner_id, blocked_id),
    CHECK (owner_id <> blocked_id)
);

-- Bot IDs are local to their owner's database. Only the owner can publish a
-- bot; copy its immutable name from that roster, never from the request.
-- Removing the friendship withdraws grants in BOTH directions. Reconnecting
-- does not restore a grant or give a new grant an old revision.
CREATE SEQUENCE croffle.bot_share_revisions;
CREATE TABLE croffle.bot_shares (
    owner_id text COLLATE "C" NOT NULL,
    friend_id text COLLATE "C" NOT NULL,
    bot_id bigint NOT NULL CHECK (bot_id > 0),
    bot_name text NOT NULL CHECK (char_length(bot_name) BETWEEN 1 AND 64),
    allow_bots boolean NOT NULL,
    rules text NOT NULL CHECK (octet_length(rules) <= 4096),
    revision bigint NOT NULL DEFAULT nextval('croffle.bot_share_revisions'),
    left_id text GENERATED ALWAYS AS (least(owner_id, friend_id)) STORED,
    right_id text GENERATED ALWAYS AS (greatest(owner_id, friend_id)) STORED,
    PRIMARY KEY (owner_id, friend_id, bot_id),
    FOREIGN KEY (left_id, right_id) REFERENCES croffle.friends ON DELETE CASCADE
);
CREATE INDEX bot_shares_pair ON croffle.bot_shares (left_id, right_id);

-- A block is visible only to its author. No public directory, even for a
-- paired device: only the two ends of a request or friendship see that edge.
CREATE VIEW croffle.social_contacts AS
SELECT edge.me, edge.relation, u.id, u.name, u.username, u.avatar, u.status, u.revision
FROM (
    SELECT left_id AS me, right_id AS contact,
           CASE WHEN accepted THEN 'friend' WHEN requested_by = left_id THEN 'outgoing'
                ELSE 'incoming' END AS relation
    FROM croffle.friends
    UNION ALL
    SELECT right_id, left_id,
           CASE WHEN accepted THEN 'friend' WHEN requested_by = right_id THEN 'outgoing'
                ELSE 'incoming' END
    FROM croffle.friends
    UNION ALL
    SELECT owner_id, blocked_id, 'blocked' FROM croffle.blocks
) edge
JOIN croffle.users u ON u.id = edge.contact AND u.provisioned AND NOT u.suspended;
