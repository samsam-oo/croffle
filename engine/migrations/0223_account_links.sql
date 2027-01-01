-- The public cancellation handle is independent of the bearer token and its
-- digest. A NULL issuer covers legacy rows and operator-issued credentials.
ALTER TABLE croffle.pairing_tokens
    ALTER COLUMN expires_at DROP NOT NULL,
    ADD COLUMN link_id text NOT NULL DEFAULT replace(gen_random_uuid()::text, '-', ''),
    ADD COLUMN issued_by_device bigint,
    ADD COLUMN created_at timestamptz,
    ADD COLUMN reusable boolean NOT NULL DEFAULT false,
    ADD COLUMN claim_hashes bytea[] NOT NULL DEFAULT '{}',
    ADD UNIQUE (workspace_id, link_id),
    ADD CHECK (kind = 'device' OR (NOT reusable AND expires_at IS NOT NULL));

ALTER TABLE croffle.member_invites
    ALTER COLUMN expires_at DROP NOT NULL,
    ADD COLUMN link_id text NOT NULL DEFAULT replace(gen_random_uuid()::text, '-', ''),
    ADD COLUMN issued_by_device bigint,
    ADD COLUMN created_at timestamptz,
    ADD COLUMN reusable boolean NOT NULL DEFAULT false,
    ADD COLUMN claim_hashes bytea[] NOT NULL DEFAULT '{}',
    ADD UNIQUE (workspace_id, link_id);

-- A pre-upgrade row, including one imported later, was issued five minutes
-- before its deadline. New writers supply the actual issuance instant.
