-- OAuth for external AI apps that connect to a bot through the engine's own
-- MCP endpoint (engine/src/connect/oauth.rs). Codes, tokens, and request
-- IDs are stored only as SHA-256 digests of their random bytes.

-- Apps that registered themselves (public clients without a secret).
-- Anyone may register, so clients no device ever approved are few and the
-- least recently used ones are dropped first; approved ones stay.
CREATE TABLE croffle.connect_clients (
    id text PRIMARY KEY CHECK (id ~ '^[0-9a-f]{32}$'),
    -- Chosen by the app; never proof of who it is.
    name text NOT NULL CHECK (octet_length(name) BETWEEN 1 AND 128),
    redirect_uris text[] NOT NULL CHECK (cardinality(redirect_uris) BETWEEN 1 AND 10),
    approved boolean NOT NULL DEFAULT FALSE,
    used_at timestamptz NOT NULL DEFAULT now()
);

-- Authorization requests waiting for a device to allow or deny them. The
-- row is deleted by that decision, so each is decided once.
CREATE TABLE croffle.connect_requests (
    hash bytea PRIMARY KEY CHECK (octet_length(hash) = 32),
    client_id text NOT NULL REFERENCES croffle.connect_clients (id) ON DELETE CASCADE,
    redirect_uri text NOT NULL,
    state text,
    -- The PKCE S256 challenge: the SHA-256 of the app's verifier.
    challenge bytea NOT NULL CHECK (octet_length(challenge) = 32),
    resource text NOT NULL,
    scopes text[] NOT NULL,
    expires_at timestamptz NOT NULL
);

-- One approved connection of an app to one bot, which never changes.
-- Revoking it, or the device that approved it, deletes the row.
CREATE TABLE croffle.connect_grants (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    bot_id bigint NOT NULL REFERENCES croffle.bots (id),
    device_id bigint NOT NULL REFERENCES croffle.devices (id) ON DELETE CASCADE,
    client_id text NOT NULL REFERENCES croffle.connect_clients (id),
    client_name text NOT NULL,
    resource text NOT NULL,
    -- In force now; a device may change them within allowed_scopes, the
    -- scopes approved at consent.
    scopes text[] NOT NULL,
    allowed_scopes text[] NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    last_used_at timestamptz,
    expires_at timestamptz NOT NULL,
    -- The only valid access token.
    access_hash bytea NOT NULL UNIQUE CHECK (octet_length(access_hash) = 32),
    access_expires_at timestamptz NOT NULL,
    -- A refresh token is a part that stays the same for the grant and a part
    -- that every refresh replaces. A known family with another second part is
    -- a token used before, so no used token has to be kept.
    refresh_family bytea NOT NULL UNIQUE CHECK (octet_length(refresh_family) = 32),
    refresh_hash bytea NOT NULL CHECK (octet_length(refresh_hash) = 32),
    CHECK (scopes <@ allowed_scopes)
);
CREATE INDEX connect_grants_bot ON croffle.connect_grants (bot_id);
CREATE INDEX connect_grants_device ON croffle.connect_grants (device_id);

-- Authorization codes. A used code stays until it expires, with the grant
-- it created, so using it again revokes that grant.
CREATE TABLE croffle.connect_codes (
    hash bytea PRIMARY KEY CHECK (octet_length(hash) = 32),
    client_id text NOT NULL REFERENCES croffle.connect_clients (id),
    redirect_uri text NOT NULL,
    challenge bytea NOT NULL CHECK (octet_length(challenge) = 32),
    resource text NOT NULL,
    bot_id bigint NOT NULL REFERENCES croffle.bots (id),
    device_id bigint NOT NULL REFERENCES croffle.devices (id) ON DELETE CASCADE,
    scopes text[] NOT NULL,
    grant_id bigint REFERENCES croffle.connect_grants (id) ON DELETE CASCADE,
    expires_at timestamptz NOT NULL
);

-- Registrations and authorization requests in the current one-minute
-- window, per source as in croffle.pair_attempts. Older rows are pruned on
-- each attempt, so the table never holds more rows than the global limits.
CREATE TABLE croffle.connect_attempts (
    kind text NOT NULL CHECK (kind IN ('register', 'authorize')),
    source bytea NOT NULL CHECK (octet_length(source) = 16),
    window_start timestamptz NOT NULL,
    attempts integer NOT NULL CHECK (attempts > 0),
    PRIMARY KEY (kind, source)
);
