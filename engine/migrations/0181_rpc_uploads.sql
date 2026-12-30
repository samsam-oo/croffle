-- A completed RPC upload and its retry receipt are committed atomically.
-- The device row lock serializes completions across connections and engines.
-- Keep the small receipt even when the staged file expires or is attached:
-- neither a lost reply nor a late retry may create a second upload.
CREATE TABLE croffle.rpc_uploads (
    device_id bigint NOT NULL REFERENCES croffle.devices (id) ON DELETE CASCADE,
    token bytea NOT NULL CHECK (octet_length(token) = 16),
    fingerprint bytea NOT NULL CHECK (octet_length(fingerprint) = 32),
    upload_id text NOT NULL CHECK (upload_id ~ '^[0-9a-f]{32}$'),
    PRIMARY KEY (device_id, token)
);
