-- Pairing and device authentication. Secrets are stored only as SHA-256
-- digests of their 32 random bytes; the plain values never reach the
-- database.

-- One-time pairing tokens. A redeemed token is deleted, so a row is a
-- token that can still be used until expires_at.
CREATE TABLE croffle.pairing_tokens (
    hash bytea PRIMARY KEY CHECK (octet_length(hash) = 32),
    kind text NOT NULL CHECK (kind IN ('device', 'node')),
    expires_at timestamptz NOT NULL
);

-- Paired devices and nodes. Revoked rows stay for the operator's list.
CREATE TABLE croffle.devices (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    kind text NOT NULL CHECK (kind IN ('device', 'node')),
    key_hash bytea NOT NULL UNIQUE CHECK (octet_length(key_hash) = 32),
    created_at timestamptz NOT NULL DEFAULT now(),
    revoked_at timestamptz
);

-- Pairing attempts in the current fixed window, one row per source
-- (IPv4 address or IPv6 /64). Rows from older windows are pruned on each
-- attempt, so the table never holds more rows than the global limit.
CREATE TABLE croffle.pair_attempts (
    source bytea PRIMARY KEY CHECK (octet_length(source) = 16),
    window_start timestamptz NOT NULL,
    attempts integer NOT NULL CHECK (attempts > 0)
);
