-- Each workspace has its own database. Keep the revision through removal:
-- a registration started before enrollment cannot finish after removal.
-- The credential contains the public key and counter, never a private key.
CREATE TABLE croffle.vault_passkey (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    revision bigint NOT NULL DEFAULT 0,
    credential jsonb
);
INSERT INTO croffle.vault_passkey DEFAULT VALUES;
