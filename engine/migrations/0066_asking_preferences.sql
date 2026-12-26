-- Answers a user chose, one by one, to have a bot remember
-- (engine/src/ai/tools/asking/preferences.rs), never kept on their own. Only
-- the bot's direct app chats receive them; a file is never one. How often a
-- bot asks is a setting, `bot.<id>.asking` (engine/src/settings.rs).
CREATE TABLE croffle.asking_preferences (
    bot_id bigint NOT NULL REFERENCES croffle.bots (id),
    -- SHA-256 of the card's and the question's titles, ignoring case and
    -- spacing: answering the same question again replaces its answer.
    key bytea NOT NULL CHECK (octet_length(key) = 32),
    topic text NOT NULL,
    question text NOT NULL,
    -- In words: option labels, never the IDs of a card.
    answer jsonb NOT NULL CHECK (octet_length(answer::text) <= 16384),
    saved_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (bot_id, key)
);
