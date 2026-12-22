-- Chats that hold only the conversation of a channel connection
-- (engine/src/channels/conversation.rs). The engine still records the
-- messages there, but the chat list (engine/src/chat/tree.rs) leaves these
-- chats out and nobody writes in them from the app.
--
-- A chat made for a connection before this migration is one too: a direct
-- chat other than its bot's primary one whose history is nothing but
-- `channel` events. The events alone decide, since the rows that tie a chat
-- to its connection go when the connection is removed. A chat somebody also
-- wrote in stays listed. Nothing is deleted.
ALTER TABLE croffle.sessions
    ADD COLUMN channel_only boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT sessions_channel_only
        CHECK (NOT channel_only OR (NOT is_primary AND cardinality(members) = 0));

UPDATE croffle.sessions s SET channel_only = true
WHERE NOT s.is_primary
    AND cardinality(s.members) = 0
    AND EXISTS (
        SELECT 1 FROM croffle.events e
        WHERE e.session_id = s.id AND e.kind = 'channel'
    )
    AND NOT EXISTS (
        SELECT 1 FROM croffle.events e
        WHERE e.session_id = s.id AND e.kind <> 'channel'
    );
