-- A bot's AI order (`bot.<id>.ai`, engine/src/settings.rs) is never empty:
-- a bot without an AI account holds the sole unbound step
-- `{"provider": null, "account_id": null, "model": ""}`, which runs no
-- account, as no steps did. Metadata only; no credentials.

-- An order may now hold up to 512 steps of the longest provider, account
-- ID, model, and effort, in Fast mode (128 KiB as `jsonb` text); every
-- other key keeps the 16 KiB bound.
ALTER TABLE croffle.settings DROP CONSTRAINT settings_value_check;
ALTER TABLE croffle.settings ADD CONSTRAINT settings_value_check CHECK (
    (jsonb_typeof(value) <> 'null' OR key = 'ai.default')
    AND octet_length(value::text) <= CASE
        WHEN key ~ '^bot\.[0-9]+\.ai$' THEN 131072
        ELSE 16384
    END
);

-- Each stored order without steps is rewritten in place to the unbound
-- step: no event, and `updated_by` and `updated_at` stay, so the choice
-- stays its writer's and still counts as the bot's own (the first sign-in
-- never switches it).
UPDATE croffle.settings
SET value = '{"steps": [{"provider": null, "account_id": null, "model": ""}]}'::jsonb
WHERE key ~ '^bot\.[0-9]+\.ai$' AND value = '{"steps": []}'::jsonb;
