-- The installation directory lives in the original database. A workspace's
-- identity and database never move when ownership changes hands. The route is
-- only a hint for locating a credential, not proof of access to the workspace.
CREATE TABLE croffle.users (
    id text PRIMARY KEY DEFAULT replace(gen_random_uuid()::text, '-', '')
        CHECK (id ~ '^[0-9a-f]{32}$'),
    route bytea NOT NULL UNIQUE DEFAULT substring(uuid_send(gen_random_uuid()) from 1 for 8)
        CHECK (octet_length(route) = 8),
    is_primary boolean NOT NULL DEFAULT false,
    provisioned boolean NOT NULL DEFAULT false,
    invited_by text REFERENCES croffle.users (id),
    role text NOT NULL DEFAULT 'member' CHECK (role IN ('owner', 'admin', 'member')),
    suspended boolean NOT NULL DEFAULT false,
    username text COLLATE "C" NOT NULL UNIQUE CHECK (username ~ '^[a-z0-9_]{3,32}$'),
    name text NOT NULL CHECK (octet_length(name) BETWEEN 1 AND 80),
    avatar text NOT NULL DEFAULT '' CHECK (octet_length(avatar) <= 98304),
    status text NOT NULL DEFAULT '' CHECK (octet_length(status) <= 280),
    CHECK (NOT is_primary OR provisioned),
    CHECK (role <> 'owner' OR (provisioned AND NOT suspended))
);
CREATE UNIQUE INDEX users_primary ON croffle.users (is_primary) WHERE is_primary;
CREATE UNIQUE INDEX users_owner ON croffle.users (role) WHERE role = 'owner';

-- Installations without a public profile still have an account. Preserve the
-- ID embedded in existing room timelines, credentials and pending requests.
INSERT INTO croffle.users (id, name, username, role, is_primary, provisioned)
SELECT coalesce(id, replace(gen_random_uuid()::text, '-', '')), coalesce(name, 'Owner'),
       'owner', 'owner', true, true
FROM (SELECT true AS singleton) AS first_user
LEFT JOIN croffle.people_profile USING (singleton);

-- Other workspaces carry their rooms in their own databases. Their membership
-- is bound to the authenticated local account, not a per-database singleton.
ALTER TABLE croffle.people_rooms DROP CONSTRAINT people_rooms_me_fkey;
DROP TABLE croffle.people_profile;
