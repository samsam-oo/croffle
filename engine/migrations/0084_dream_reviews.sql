-- Dream has its own position and daily limit. A switch can invalidate a
-- claim (from croffle.idle_claims) but never gives back a day already used.
CREATE TABLE croffle.dream_reviews (
    bot_id bigint PRIMARY KEY REFERENCES croffle.bots (id) ON DELETE CASCADE,
    since bigint NOT NULL DEFAULT 0 CHECK (since >= 0),
    cursor bigint NOT NULL DEFAULT 0 CHECK (cursor >= 0),
    last_day date,
    claim bigint,
    claim_expires timestamptz,
    ideas text[] NOT NULL DEFAULT '{}',
    ideas_until timestamptz,
    CHECK ((claim IS NULL) = (claim_expires IS NULL))
);

-- Capture may already have reviewed recent turns. Start at its consent
-- boundary, not its progress, so Dream can still compare those chats.
INSERT INTO croffle.dream_reviews (bot_id, since, cursor)
SELECT b.id, COALESCE(r.since, 0), COALESCE(r.since, 0)
FROM croffle.bots b LEFT JOIN croffle.idle_reviews r ON r.bot_id = b.id;

-- Extend old choices in place without changing the writer or time. Never
-- fill in half a Dream policy or turn a damaged setting into a valid one.
UPDATE croffle.settings
SET value = value || '{"dream": true, "dream_hour": 3}'::jsonb
WHERE key ~ '^bot\.[1-9][0-9]*\.learning$'
  AND jsonb_typeof(value) = 'object' AND octet_length(value::text) <= 128
  AND value ?& ARRAY['memory', 'skills', 'skill_steps', 'auto_enable']
  AND NOT (value ?| ARRAY['dream', 'dream_hour']);
