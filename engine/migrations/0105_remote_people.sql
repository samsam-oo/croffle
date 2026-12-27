-- The principal namespace is shared, not the directory. None of the new
-- identities has a route, role, device, workspace or management authority.
CREATE TABLE croffle.social_principals (
    id text PRIMARY KEY CHECK (id ~ '^[0-9a-f]{32}$')
);
INSERT INTO croffle.social_principals SELECT id FROM croffle.users;

CREATE TABLE croffle.remote_people (
    id text PRIMARY KEY,
    domain text COLLATE "C" NOT NULL,
    username text COLLATE "C" NOT NULL CHECK (username ~ '^[a-z0-9_]{3,32}$'),
    name text NOT NULL CHECK (octet_length(name) BETWEEN 1 AND 80),
    avatar text NOT NULL CHECK (octet_length(avatar) <= 98304),
    status text NOT NULL CHECK (octet_length(status) <= 280),
    revision bigint NOT NULL DEFAULT 0,
    current_handle boolean NOT NULL DEFAULT true
);
CREATE UNIQUE INDEX remote_handle ON croffle.remote_people (domain, username) WHERE current_handle;

-- AFTER INSERT matters for ON CONFLICT: updating a known profile must
-- neither re-register its ID nor reserve an ID for an ignored local insert.
CREATE FUNCTION croffle.register_principal() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO croffle.social_principals (id) VALUES (NEW.id);
    RETURN NULL;
END
$$;
CREATE TRIGGER register_local AFTER INSERT ON croffle.users
    FOR EACH ROW EXECUTE FUNCTION croffle.register_principal();
CREATE TRIGGER register_remote AFTER INSERT ON croffle.remote_people
    FOR EACH ROW EXECUTE FUNCTION croffle.register_principal();

CREATE FUNCTION croffle.revise_remote() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.id, NEW.domain) IS DISTINCT FROM (OLD.id, OLD.domain) THEN
        RAISE EXCEPTION 'remote identity is immutable';
    END IF;
    NEW.revision := OLD.revision + 1;
    RETURN NEW;
END
$$;
CREATE TRIGGER remote_revise BEFORE UPDATE ON croffle.remote_people
    FOR EACH ROW EXECUTE FUNCTION croffle.revise_remote();

-- A remote ticket names one occurrence of a relationship on both engines.
-- The inbox's request_id remains independently generated on this engine.
ALTER TABLE croffle.friends
    DROP CONSTRAINT friends_left_id_fkey, DROP CONSTRAINT friends_right_id_fkey,
    ADD FOREIGN KEY (left_id) REFERENCES croffle.social_principals,
    ADD FOREIGN KEY (right_id) REFERENCES croffle.social_principals,
    ADD COLUMN remote_ticket text CHECK (remote_ticket ~ '^[0-9a-f]{32}$');
ALTER TABLE croffle.blocks DROP CONSTRAINT blocks_blocked_id_fkey,
    ADD FOREIGN KEY (blocked_id) REFERENCES croffle.social_principals;
ALTER TABLE croffle.local_members DROP CONSTRAINT local_members_user_id_fkey,
    ADD FOREIGN KEY (user_id) REFERENCES croffle.social_principals;

CREATE VIEW croffle.social_people AS
    SELECT id, name, username, avatar, status, revision, provisioned, suspended FROM croffle.users
    UNION ALL
    SELECT id, name, username || '@' || domain, avatar, status, revision, true, false
    FROM croffle.remote_people;

CREATE OR REPLACE VIEW croffle.social_contacts AS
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
JOIN croffle.social_people u ON u.id = edge.contact AND u.provisioned AND NOT u.suspended;

CREATE VIEW croffle.social_links AS
SELECT u.id AS me, p.id AS peer, p.domain, f.remote_ticket AS ticket, f.accepted, f.requested_by
FROM croffle.friends f JOIN croffle.users u ON u.id IN (f.left_id, f.right_id)
JOIN croffle.remote_people p ON p.id = CASE WHEN f.left_id = u.id THEN f.right_id ELSE f.left_id END
WHERE f.remote_ticket IS NOT NULL;

-- Resolving a handle confers no authority. Only an authenticated answer to
-- this exact local request can create the outgoing side of an edge.
CREATE TABLE croffle.social_requests (
    ticket text PRIMARY KEY DEFAULT replace(gen_random_uuid()::text, '-', ''),
    me text NOT NULL REFERENCES croffle.users,
    domain text COLLATE "C" NOT NULL,
    username text COLLATE "C" NOT NULL,
    revision bigint NOT NULL,
    expires timestamptz NOT NULL DEFAULT now() + interval '7 days',
    UNIQUE (me, domain, username)
);

-- Coalesce profile edits, including display-name changes through the old
-- room API. A domain receives a profile only while a live edge exists.
CREATE TABLE croffle.social_updates (
    me text NOT NULL REFERENCES croffle.users,
    domain text COLLATE "C" NOT NULL,
    PRIMARY KEY (me, domain)
);
CREATE FUNCTION croffle.social_changed() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO croffle.social_updates
    SELECT DISTINCT me, domain FROM croffle.social_links WHERE me = NEW.id
    ON CONFLICT (me, domain) DO UPDATE SET me = EXCLUDED.me;
    RETURN NULL;
END
$$;
CREATE TRIGGER social_changed AFTER UPDATE OF username, name, status, avatar, suspended ON croffle.users
    FOR EACH ROW WHEN ((OLD.username, OLD.name, OLD.status, OLD.avatar, OLD.suspended)
        IS DISTINCT FROM (NEW.username, NEW.name, NEW.status, NEW.avatar, NEW.suspended))
    EXECUTE FUNCTION croffle.social_changed();
