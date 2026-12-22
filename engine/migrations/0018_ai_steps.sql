-- A bot's AI choice (`bot.<id>.ai`, engine/src/settings.rs) becomes an
-- ordered list of steps, each an account with its own model:
-- `{"steps": [{"provider": "codex"|"claude", "account_id": n|null,
-- "model": "…"}]}`. `account_id` null is every account of the provider in
-- ID order (only as the sole step); no steps is no AI. `ai.default` and
-- `ai.first_sign_in` are unchanged. Metadata only; no credentials.

-- A bot's order may hold up to 512 steps with their models (96 KiB as
-- `jsonb` text); every other key keeps the 16 KiB bound.
ALTER TABLE croffle.settings DROP CONSTRAINT settings_value_check;
ALTER TABLE croffle.settings ADD CONSTRAINT settings_value_check CHECK (
    (jsonb_typeof(value) <> 'null' OR key = 'ai.default')
    AND octet_length(value::text) <= CASE
        WHEN key ~ '^bot\.[0-9]+\.ai$' THEN 98304
        ELSE 16384
    END
);

-- Each old choice `{"provider", "model", "accounts"}` is rewritten in place:
-- no event, and `updated_by` and `updated_at` stay, so a choice stays its
-- writer's. No provider becomes no steps. A provider with no accounts
-- (every account of it) becomes one automatic step with the old model. An
-- explicit order becomes one step per account still present, in order,
-- with the old model for accounts of the old provider and the CLI's default
-- for the others, as runs used them; accounts that no longer exist were
-- skipped by runs and are dropped, and an order left empty has no AI.
--
-- The engine's 1 KiB request body never stored more than 269 accounts. An
-- order of more than 512 existing accounts could only come from outside the
-- engine; the migration then fails rather than lose any of it.
DO $$
BEGIN
    IF EXISTS (
        SELECT 1
        FROM croffle.settings s
        WHERE s.key ~ '^bot\.[0-9]+\.ai$' AND s.value ? 'provider'
            AND (
                SELECT count(*)
                FROM jsonb_array_elements(s.value -> 'accounts') AS o (id)
                JOIN croffle.ai_accounts a ON a.id = (o.id #>> '{}')::bigint
            ) > 512
    ) THEN
        RAISE EXCEPTION 'a bot''s AI order holds more than 512 accounts';
    END IF;
END
$$;

UPDATE croffle.settings s
SET value = jsonb_build_object('steps', CASE
    WHEN s.value -> 'provider' = 'null'::jsonb THEN '[]'::jsonb
    WHEN jsonb_array_length(s.value -> 'accounts') = 0 THEN jsonb_build_array(
        jsonb_build_object(
            'provider', s.value -> 'provider',
            'account_id', NULL,
            'model', s.value -> 'model'
        )
    )
    ELSE coalesce(
        (
            SELECT jsonb_agg(t.step ORDER BY t.n)
            FROM (
                SELECT
                    jsonb_build_object(
                        'provider', a.provider,
                        'account_id', a.id,
                        'model', CASE
                            WHEN to_jsonb(a.provider) = s.value -> 'provider'
                                THEN s.value -> 'model'
                            ELSE '""'::jsonb
                        END
                    ) AS step,
                    o.n
                FROM jsonb_array_elements(s.value -> 'accounts') WITH ORDINALITY AS o (id, n)
                JOIN croffle.ai_accounts a ON a.id = (o.id #>> '{}')::bigint
            ) t
        ),
        '[]'::jsonb
    )
END)
WHERE s.key ~ '^bot\.[0-9]+\.ai$' AND s.value ? 'provider';
