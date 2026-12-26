-- Automatic learning is a setting of each bot (`bot.<id>.learning`,
-- engine/src/settings.rs), on unless turned off there, and no longer an
-- environment variable of the engine.
--
-- `since` is the event with which the bot's switch was last turned, either
-- way: a turn whose own message is not after it is never sent. `cursor`
-- cannot tell, because a turn that began before the switch was turned may
-- end after it, and a message can wait while an earlier reply is written.
ALTER TABLE croffle.idle_reviews
    ADD COLUMN since bigint NOT NULL DEFAULT 0 CHECK (since >= 0);
ALTER TABLE croffle.skill_reviews
    ADD COLUMN since bigint NOT NULL DEFAULT 0 CHECK (since >= 0);

-- Nothing records whether an engine ran with CROFFLE_IDLE_REVIEW=0, so chat
-- from before this migration is never sent for review: every existing bot
-- starts after the newest event. Notes already filed stay. Bots created
-- later start at 0.
INSERT INTO croffle.idle_reviews AS r (bot_id, cursor, seen, since)
SELECT b.id, last.cursor, last.cursor, last.cursor
FROM croffle.bots b
CROSS JOIN (SELECT COALESCE(max(cursor), 0) AS cursor FROM croffle.events) last
ON CONFLICT (bot_id) DO UPDATE
SET cursor = EXCLUDED.cursor, seen = EXCLUDED.seen, since = EXCLUDED.since,
    seen_at = now(), attempts = 0, retry_at = NULL, claim = NULL, claim_expires = NULL;

-- An engine started with skill learning off left no rows here; one that had
-- it on goes on where it was.
UPDATE croffle.skill_reviews SET since = l.since FROM croffle.skill_learning l;
