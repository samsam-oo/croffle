-- The `echo` AI provider is removed (engine/src/ai/data.rs): only `codex`
-- and `claude` remain, and a default or bot choice without a provider is
-- the JSON value `null` (never SQL NULL; the column stays NOT NULL).
-- Metadata only; no credentials.

-- `ai.default` may now hold JSON `null`; every other key still may not.
ALTER TABLE croffle.settings DROP CONSTRAINT settings_value_check;
ALTER TABLE croffle.settings ADD CONSTRAINT settings_value_check CHECK (
    (jsonb_typeof(value) <> 'null' OR key = 'ai.default')
    AND octet_length(value::text) <= 16384
);

-- Stored `echo` becomes no provider in place: no event, and `updated_by`
-- and `updated_at` stay. A seeded default (`updated_by` NULL) stays
-- untouched for the first sign-in (migration 0012); one a device wrote
-- stays that device's. A bot's explicit `echo` choice stays its own choice
-- rather than following the default.
UPDATE croffle.settings SET value = 'null'::jsonb
WHERE key = 'ai.default' AND value = '"echo"'::jsonb;

UPDATE croffle.settings
SET value = '{"provider": null, "model": "", "accounts": []}'::jsonb
WHERE key ~ '^bot\.[0-9]+\.ai$' AND value -> 'provider' = '"echo"'::jsonb;
