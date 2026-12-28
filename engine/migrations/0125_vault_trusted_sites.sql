-- Standing consent to use one login revision on a site it isn't saved for.
-- Kept apart from the sealed entries: a record can outlive its login or bot
-- so that the user can still see and revoke it. Rows are never updated.
-- `identity` is a one-way digest of the exact revision. Never store a live
-- login's provider IDs, version or references here.
CREATE TABLE croffle.vault_trusted_sites (
    id text PRIMARY KEY CHECK (id ~ '^[0-9a-f]{32}$'),
    bot bigint NOT NULL REFERENCES croffle.bot_records (id),
    origin text NOT NULL CHECK (octet_length(origin) BETWEEN 1 AND 512),
    identity text NOT NULL CHECK (identity ~ '^[0-9a-f]{64}$'),
    name text NOT NULL CHECK (octet_length(name) BETWEEN 1 AND 4096),
    source text NOT NULL CHECK (octet_length(source) BETWEEN 1 AND 512),
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (bot, origin, identity)
);
