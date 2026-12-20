-- Idle MEMORY review (engine/src/documents/idle.rs): while a bot is quiet,
-- a separate one-shot model run reads its successful chat turns since the
-- last review and updates the bot's MEMORY document. The event log is the
-- durable queue; this table holds each bot's position in it and the review
-- bookkeeping. Metadata only: no chat text, no credentials.
CREATE TABLE croffle.idle_reviews (
    bot_id bigint PRIMARY KEY REFERENCES croffle.bots (id),
    -- Cursor of the last `assistant` event whose turn was reviewed (or
    -- dropped after repeated failures); later turns are pending.
    cursor bigint NOT NULL DEFAULT 0 CHECK (cursor >= 0),
    -- Newest `assistant` event seen and since when: the bot is quiet once it
    -- stayed the newest for the quiet period.
    seen bigint NOT NULL DEFAULT 0 CHECK (seen >= 0),
    seen_at timestamptz NOT NULL DEFAULT now(),
    -- Failed attempts at the pending batch that may have been charged.
    attempts integer NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    retry_at timestamptz,
    -- Engine instance reviewing the bot, until the claim expires; one review
    -- per bot at a time across engine instances.
    claim bigint,
    claim_expires timestamptz,
    reviewed_at timestamptz,
    CHECK ((claim IS NULL) = (claim_expires IS NULL))
);

CREATE SEQUENCE croffle.idle_claims;

-- Chat that happened before this migration is never sent for review: every
-- existing bot starts after the newest event. Bots created later start at 0.
INSERT INTO croffle.idle_reviews (bot_id, cursor, seen)
SELECT b.id, last.cursor, last.cursor
FROM croffle.bots b
CROSS JOIN (SELECT COALESCE(max(cursor), 0) AS cursor FROM croffle.events) last;

-- Turn lookups of the review and the newest-reply check of idle writes
-- (engine/src/documents.rs): per bot and kind, newest first.
CREATE INDEX events_chat_turns ON croffle.events (bot_id, kind, cursor DESC)
    WHERE kind IN ('user', 'ai_started', 'assistant_part', 'assistant');
