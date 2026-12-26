-- The hour on a saved policy always meant UTC. Preserve that meaning, the
-- writer and the write time. Leave incomplete policies invalid.
UPDATE croffle.settings
SET value = value || '{"dream_zone": "UTC"}'::jsonb
WHERE key ~ '^bot\.[1-9][0-9]*\.learning$'
  AND jsonb_typeof(value) = 'object' AND octet_length(value::text) <= 128
  AND value ?& ARRAY['memory', 'skills', 'skill_steps', 'auto_enable', 'dream', 'dream_hour']
  AND NOT (value ? 'dream_zone');

ALTER TABLE croffle.dream_reviews
    ADD COLUMN attempts integer NOT NULL DEFAULT 0 CHECK (attempts BETWEEN 0 AND 3),
    ADD COLUMN retry_at timestamptz,
    ADD COLUMN window_start_ms bigint;

-- Each old reservation used up that day (no retry). For bots already past
-- their first review, don't open a wider history window on upgrade. Others
-- get their first seven-day boundary when Dream starts reading.
UPDATE croffle.dream_reviews
SET attempts = CASE WHEN last_day IS NULL THEN 0 ELSE 1 END,
    window_start_ms = CASE WHEN cursor > since THEN
        floor(extract(epoch FROM now() - interval '168 hours') * 1000)::bigint END
WHERE last_day IS NOT NULL OR cursor > since;
