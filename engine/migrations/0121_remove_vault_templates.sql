-- Templates only stored field definitions. Each item already owns its fields;
-- its authenticated metadata and sealed generation must stay byte-for-byte intact.
DELETE FROM croffle.vault_entries WHERE kind = 'template';

-- Identify the unnamed kind/generation check by its columns, not by the
-- suffix PostgreSQL assigned alongside the metadata/id check.
DO $$
DECLARE
    generation_check name;
BEGIN
    SELECT conname INTO STRICT generation_check
    FROM pg_constraint
    WHERE conrelid = 'croffle.vault_entries'::regclass AND contype = 'c'
      AND conkey @> ARRAY[
          (SELECT attnum FROM pg_attribute WHERE attrelid = conrelid AND attname = 'kind'),
          (SELECT attnum FROM pg_attribute WHERE attrelid = conrelid AND attname = 'generation')
      ];
    EXECUTE format('ALTER TABLE croffle.vault_entries DROP CONSTRAINT %I', generation_check);
END $$;

ALTER TABLE croffle.vault_entries
    DROP CONSTRAINT vault_entries_kind_check,
    ALTER COLUMN generation SET NOT NULL,
    ADD CONSTRAINT vault_entries_kind_check CHECK (kind IN ('item', 'provider'));

-- Keep the revision calculation for items and providers from 0116.
CREATE OR REPLACE VIEW croffle.vault_index AS
WITH entries AS (
    SELECT *, sha256(convert_to(generation || metadata, 'UTF8')) AS revision
    FROM croffle.vault_entries
)
SELECT e.id, e.kind, e.metadata, e.generation, e.created_at,
    left(encode(CASE WHEN p.id IS NULL THEN e.revision
        ELSE sha256(e.revision || p.revision) END, 'hex'), 32) AS public_id,
    left(encode(p.revision, 'hex'), 32) AS provider_id,
    p.metadata AS provider_metadata
FROM entries e
LEFT JOIN entries p
    ON p.kind = 'provider' AND p.id = e.metadata::jsonb ->> 'provider';
