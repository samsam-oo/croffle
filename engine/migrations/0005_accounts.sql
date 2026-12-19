-- AI account credentials, sealed with AES-256-GCM by the engine under a key
-- supplied from outside the disk (CROFFLE_ACCOUNT_KEY). Only ciphertext is
-- stored; the provider is bound into the seal as associated data.
CREATE TABLE croffle.accounts (
    provider text PRIMARY KEY CHECK (provider IN ('codex', 'claude')),
    nonce bytea NOT NULL CHECK (octet_length(nonce) = 12),
    sealed bytea NOT NULL CHECK (octet_length(sealed) BETWEEN 17 AND 65552),
    updated_at timestamptz NOT NULL DEFAULT now()
);
