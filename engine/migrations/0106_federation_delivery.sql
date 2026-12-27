-- Serializing the counter update per destination keeps commit order even
-- when several workspaces publish in parallel. Gaps (stale data) are fine.
CREATE TABLE croffle.federation_sent (
    domain text PRIMARY KEY,
    last_sent bigint NOT NULL CHECK (last_sent > 0)
);

CREATE TABLE croffle.federation_outbox (
    domain text NOT NULL REFERENCES croffle.federation_sent(domain),
    seq bigint NOT NULL CHECK (seq > 0),
    kind text NOT NULL CHECK (kind IN ('social', 'room')),
    body jsonb NOT NULL,
    due timestamptz NOT NULL DEFAULT clock_timestamp(),
    attempts integer NOT NULL DEFAULT 0,
    -- Digest of the exact nonce-bearing delivery, valid only while leased.
    proof bytea CHECK (octet_length(proof) = 32),
    PRIMARY KEY (domain, seq)
);
CREATE UNIQUE INDEX federation_one_lease ON croffle.federation_outbox (domain)
    WHERE proof IS NOT NULL;

-- Keep the last decision, not a second copy of every message. A retry of
-- a rejected delivery after a lost response must still be rejected.
CREATE TABLE croffle.federation_received (
    domain text PRIMARY KEY,
    seq bigint NOT NULL CHECK (seq >= 0),
    accepted boolean NOT NULL
);

-- One global row and a bounded number of IPv4 or IPv6 /64 source rows.
CREATE TABLE croffle.federation_attempts (
    source bytea PRIMARY KEY,
    minute timestamptz NOT NULL,
    attempts integer NOT NULL
);
