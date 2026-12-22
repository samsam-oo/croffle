-- Optional integration providers (engine/src/integrations/registry.rs):
-- named provider profiles and the app accounts connected through them.
-- Metadata only: a profile's API key is a sealed file on the engine's disk
-- (engine/src/integrations/vault.rs), and app tokens stay at the provider.
--
-- Writers serialize on an advisory lock. IDs are random and never reused. A
-- `generation` is 32 random bytes as lowercase hex: a profile's names its
-- key file and changes with the key, an account's changes with every
-- sign-in, so work prepared under an earlier one is refused.
CREATE TABLE croffle.integration_profiles (
    id text PRIMARY KEY CHECK (id ~ '^[0-9a-f]{32}$'),
    -- Creation order.
    position bigint GENERATED ALWAYS AS IDENTITY UNIQUE,
    name text NOT NULL CHECK (octet_length(name) BETWEEN 1 AND 64),
    -- An adapter built into the engine, such as 'composio'.
    provider text NOT NULL CHECK (provider ~ '^[a-z][a-z0-9_]{0,31}$'),
    generation text NOT NULL UNIQUE CHECK (generation ~ '^[0-9a-f]{64}$'),
    -- Random and opaque; the only user the provider ever sees for this
    -- profile. Never changes.
    user_id text NOT NULL UNIQUE CHECK (user_id ~ '^[A-Za-z0-9_-]{1,64}$'),
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE croffle.integration_accounts (
    id text PRIMARY KEY CHECK (id ~ '^app_[0-9a-f]{32}$'),
    position bigint GENERATED ALWAYS AS IDENTITY UNIQUE,
    profile_id text NOT NULL
        REFERENCES croffle.integration_profiles (id) ON DELETE CASCADE,
    app text NOT NULL CHECK (app ~ '^[a-z0-9_-]{1,64}$'),
    -- Unique per app without regard to case; the registry checks that.
    label text NOT NULL CHECK (octet_length(label) BETWEEN 1 AND 64),
    -- Who the provider says signed in; NULL when it does not say.
    identity text CHECK (octet_length(identity) BETWEEN 1 AND 320),
    -- 'revocation_failed': disconnected here, but not confirmed as deleted
    -- at the provider. No bot can use it again.
    status text NOT NULL CHECK (status IN ('connected', 'reconnect', 'revocation_failed')),
    -- Bots that may use the account; NULL is every bot, also later ones.
    bot_ids bigint[] CHECK (cardinality(bot_ids) <= 128),
    -- Bots left with only this account of the app after they lost another
    -- one: they must not use it as a default until the user confirms it.
    confirm_bot_ids bigint[] NOT NULL DEFAULT '{}',
    generation text NOT NULL UNIQUE CHECK (generation ~ '^[0-9a-f]{64}$'),
    -- The provider's ID of the connection; grants nothing without the key.
    connection_id text NOT NULL CHECK (connection_id ~ '^[A-Za-z0-9_-]{1,128}$'),
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (profile_id, connection_id),
    UNIQUE (app, label),
    CHECK (
        status <> 'revocation_failed'
        OR (bot_ids IS NOT NULL AND cardinality(bot_ids) = 0)
    )
);
