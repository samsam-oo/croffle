-- The managed chat channels and webhooks (engine/src/channels/registry.rs):
-- any number per provider, apart from the rooms linked by environment
-- variables. Metadata only: the tokens, signing secrets, and webhook URLs
-- are sealed files on the engine's disk, never stored here.
--
-- Writers serialize on an advisory lock. IDs are random and never reused.
-- Other tables reference `id` with ON DELETE CASCADE and read the rest
-- through the registry.
CREATE TABLE croffle.channel_connections (
    id text PRIMARY KEY CHECK (id ~ '^[0-9a-f]{32}$'),
    -- Creation order.
    position bigint GENERATED ALWAYS AS IDENTITY UNIQUE,
    -- Raised by every change; work prepared under an earlier one is refused.
    revision bigint NOT NULL DEFAULT 1 CHECK (revision > 0),
    -- The device the connection acts for; it is unusable once that device
    -- is no longer paired.
    sponsor bigint NOT NULL REFERENCES croffle.actors (id),
    -- The bot's user ID at the platform; empty for webhooks. Never changes.
    identity text NOT NULL CHECK (octet_length(identity) <= 64),
    -- Name of the sealed file: 32 random bytes as lowercase hex, new with
    -- every change of the secrets.
    generation text NOT NULL UNIQUE CHECK (generation ~ '^[0-9a-f]{64}$'),
    -- Up to 64 KiB of JSON, whose `jsonb` text can only gain spaces.
    config jsonb NOT NULL
        CHECK (jsonb_typeof(config) = 'object' AND octet_length(config::text) <= 131072),
    provider text NOT NULL GENERATED ALWAYS AS (config ->> 'provider') STORED
        CHECK (provider IN ('discord', 'slack', 'incoming', 'outgoing')),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CHECK ((identity = '') = (provider IN ('incoming', 'outgoing')))
);

-- One platform bot belongs to one connection, and so to one croffle bot.
CREATE UNIQUE INDEX channel_connections_identity
    ON croffle.channel_connections (provider, identity) WHERE identity <> '';
