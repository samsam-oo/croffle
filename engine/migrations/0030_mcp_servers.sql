-- The registered remote MCP servers (`mcp`, engine/src/settings.rs): up to
-- 32 servers, each with a name, a URL of up to 1 KiB without credentials,
-- and either every bot (`null`) or up to 128 bot IDs. That fits in 192 KiB
-- as `jsonb` text; every other key keeps its bound. Configuration only; no
-- credentials.
ALTER TABLE croffle.settings DROP CONSTRAINT settings_value_check;
ALTER TABLE croffle.settings ADD CONSTRAINT settings_value_check CHECK (
    (jsonb_typeof(value) <> 'null' OR key = 'ai.default')
    AND octet_length(value::text) <= CASE
        WHEN key ~ '^bot\.[0-9]+\.ai$' THEN 131072
        WHEN key = 'mcp' THEN 196608
        ELSE 16384
    END
);
