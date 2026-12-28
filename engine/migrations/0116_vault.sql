-- No values (including provider configuration and remote references) in
-- PostgreSQL. The exact text of each entry's metadata is authenticated as
-- associated data of its sealed generation; do not reformat it in place.
CREATE TABLE croffle.vault_entries (
    id text PRIMARY KEY CHECK (id ~ '^[0-9a-f]{32}$'),
    kind text NOT NULL CHECK (kind IN ('item', 'provider', 'template')),
    metadata text NOT NULL CHECK ((metadata::jsonb ->> 'id') IS NOT DISTINCT FROM id),
    generation text UNIQUE CHECK (generation ~ '^[0-9a-f]{64}$'),
    created_at timestamptz NOT NULL DEFAULT now(),
    CHECK ((generation IS NULL) = (kind = 'template'))
);

-- Clients see revision IDs, never the stable provider link inside an
-- item's authenticated metadata. Replacing either sealed file invalidates
-- pending edits and authorizations, even if grants are later restored.
-- Templates have no file or dependants: their row ID changes on every edit.
CREATE VIEW croffle.vault_index AS
WITH entries AS (
    -- Bind the final dispatch check to the exact metadata authenticated at
    -- resolution too, even if a row was changed without rotating its file.
    SELECT *, sha256(convert_to(generation || metadata, 'UTF8')) AS revision
    FROM croffle.vault_entries
)
SELECT e.id, e.kind, e.metadata, e.generation, e.created_at,
    CASE WHEN e.kind = 'template' THEN e.id ELSE
        left(encode(CASE WHEN p.id IS NULL THEN e.revision
            ELSE sha256(e.revision || p.revision) END, 'hex'), 32)
    END AS public_id,
    left(encode(p.revision, 'hex'), 32) AS provider_id,
    p.metadata AS provider_metadata
FROM entries e
LEFT JOIN entries p
    ON p.kind = 'provider' AND p.id = e.metadata::jsonb ->> 'provider';

-- Bounded separately from chat and the shared event log.
CREATE TABLE croffle.vault_activity (
    position bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    at bigint NOT NULL DEFAULT floor(extract(epoch FROM clock_timestamp())),
    bot bigint NOT NULL REFERENCES croffle.bots (id),
    origin text NOT NULL CHECK (octet_length(origin) BETWEEN 1 AND 512),
    outcome text NOT NULL CHECK (outcome IN ('submitted', 'failed', 'cancelled', 'expired', 'denied'))
);
