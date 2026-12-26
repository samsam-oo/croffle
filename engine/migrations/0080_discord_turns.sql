-- Messages of people on Discord that a bot answered, for its automatic
-- learning (engine/src/documents/idle.rs). A row is added in the transaction
-- that records the posted answer (engine/src/channels/conversation.rs) and
-- names the two `channel` events of the exchange, whose text after the first
-- newline is what was said. Failed and stopped turns, messages nobody is
-- answered for, and those of bots and webhooks have none, nor have exchanges
-- from before this migration.
CREATE TABLE croffle.discord_turns (
    reply_cursor bigint PRIMARY KEY REFERENCES croffle.events (cursor),
    -- A message is answered once.
    request_cursor bigint NOT NULL UNIQUE REFERENCES croffle.events (cursor),
    -- Platform user ID of who was answered.
    sender text NOT NULL CHECK (octet_length(sender) BETWEEN 1 AND 128),
    -- Whether the connection's rules let that answer use the bot's MEMORY.
    memory boolean NOT NULL,
    CHECK (request_cursor < reply_cursor)
);
