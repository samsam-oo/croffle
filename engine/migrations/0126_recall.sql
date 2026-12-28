-- Quote matching notes and the bot's other private chats with a message.
-- On for every bot, also the existing ones, until a device turns it off.
ALTER TABLE croffle.chat_context_settings
    ADD COLUMN recall boolean NOT NULL DEFAULT true;

-- The same words as for imports (see 0124), now for live chats too: what
-- the user wrote and finished replies, not deltas, tools or channels.
CREATE INDEX events_live_trgm ON croffle.events
    USING gin (croffle.import_words(text) gin_trgm_ops)
    WHERE kind IN ('user', 'assistant', 'assistant_part');
