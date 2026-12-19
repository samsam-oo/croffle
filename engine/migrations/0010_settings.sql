-- One key/value table for engine-wide and per-bot settings, replacing the
-- single-row croffle.telemetry. engine/src/settings.rs holds the registry
-- of keys, their value shapes, size limits, and writers; only it writes
-- here. Values are plain configuration and never secrets.
CREATE TABLE croffle.settings (
    key text PRIMARY KEY CHECK (key ~ '^[a-z][a-z0-9_]*(\.[a-z0-9_]+)*$' AND octet_length(key) <= 64),
    value jsonb NOT NULL CHECK (jsonb_typeof(value) <> 'null' AND octet_length(value::text) <= 16384),
    -- Device that wrote the value last; NULL only for a value seeded when
    -- the database was created, before any device existed.
    updated_by bigint REFERENCES croffle.devices (id),
    updated_at timestamptz NOT NULL DEFAULT now()
);

-- An answered telemetry question keeps its answer, device, and time. No
-- row means it was never answered, and then no key is written.
INSERT INTO croffle.settings (key, value, updated_by, updated_at)
SELECT 'telemetry', to_jsonb(enabled), answered_by, answered_at
FROM croffle.telemetry;

DROP TABLE croffle.telemetry;
