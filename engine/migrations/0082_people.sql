-- A public label for the one owner of this installation. An invitation or
-- room membership is never a croffle.devices credential.
CREATE TABLE croffle.people_profile (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    id text UNIQUE NOT NULL CHECK (id ~ '^[0-9a-f]{32}$'),
    name text NOT NULL CHECK (octet_length(name) BETWEEN 1 AND 80)
);

-- Only timeline crosses the exchange boundary. A host has no upstream. A
-- guest derives its room key afresh; the invite digest alone is not a key.
CREATE TABLE croffle.people_rooms (
    id text PRIMARY KEY CHECK (id ~ '^[0-9a-f]{32}$'),
    me text NOT NULL REFERENCES croffle.people_profile (id),
    bot_id bigint REFERENCES croffle.bots (id),
    rules text NOT NULL DEFAULT '' CHECK (octet_length(rules) <= 4096),
    revision bigint NOT NULL DEFAULT 0,
    timeline jsonb NOT NULL CHECK (timeline->>'id' = id),
    status text GENERATED ALWAYS AS (timeline->>'status') STORED,
    -- Counts and status change monotonically; immutable entries make this
    -- sufficient to skip sending the whole timeline on an idle poll.
    version integer GENERATED ALWAYS AS (
        100 * jsonb_array_length(timeline->'messages')
        + 10 * jsonb_array_length(timeline->'members')
        + CASE timeline->>'status' WHEN 'open' THEN 0 WHEN 'active' THEN 1 ELSE 2 END
    ) STORED,
    origin text,
    invite_hash bytea CHECK (octet_length(invite_hash) = 32),
    close_pending boolean NOT NULL DEFAULT false,
    worker_until timestamptz,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    CHECK ((origin IS NULL) = (invite_hash IS NULL)),
    CHECK ((origin IS NULL) = (timeline->>'host' = me)),
    CHECK (NOT close_pending OR (origin IS NOT NULL AND timeline->>'status' = 'closed'))
);

-- Short-lived local admission slots. A join never holds a connection or a
-- database row lock while another engine or DNS is answering.
CREATE TABLE croffle.people_joining (
    room text PRIMARY KEY CHECK (room ~ '^[0-9a-f]{32}$'),
    attempt text NOT NULL,
    expires_at timestamptz NOT NULL DEFAULT clock_timestamp() + interval '30 seconds'
);

CREATE TABLE croffle.people_invites (
    room text NOT NULL REFERENCES croffle.people_rooms (id),
    token_hash bytea PRIMARY KEY CHECK (octet_length(token_hash) = 32),
    expires_at timestamptz NOT NULL DEFAULT clock_timestamp() + interval '10 minutes'
);
CREATE INDEX people_invites_room ON croffle.people_invites (room);

-- Fixed window on the host, shared across processes. Independent of pairing.
CREATE TABLE croffle.people_redemptions (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    minute timestamptz NOT NULL,
    attempts integer NOT NULL
);

CREATE TABLE croffle.people_guests (
    room text NOT NULL REFERENCES croffle.people_rooms (id),
    member text NOT NULL CHECK (member ~ '^[0-9a-f]{32}$'),
    key_hash bytea NOT NULL CHECK (octet_length(key_hash) = 32),
    PRIMARY KEY (room, member),
    UNIQUE (room, key_hash)
);

-- A guest can recognize its own authorized posts even after a lost response
-- or a restart. The host cannot manufacture acknowledgments on its behalf.
CREATE TABLE croffle.people_sent (
    room text NOT NULL REFERENCES croffle.people_rooms (id),
    id text NOT NULL CHECK (id ~ '^[0-9a-f]{32}$'),
    digest bytea NOT NULL CHECK (octet_length(digest) = 32),
    PRIMARY KEY (room, id)
);
