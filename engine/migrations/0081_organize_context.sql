-- Organize files a single chat into a folder that already exists
-- (engine/src/chat/tree/organize.rs), so the record that undoes it may hold
-- just one. The check's other half is unchanged.
ALTER TABLE croffle.chat_organized
    DROP CONSTRAINT chat_organized_check,
    ADD CONSTRAINT chat_organized_check
        CHECK (cardinality(chats) >= 1 AND cardinality(chats) = cardinality(folders));

-- The direct chat of a connected app (engine/src/chat/tree.rs), marked for
-- good when it is made. The app's messages there are `user` events like a
-- person's, and the connection that tells them apart is deleted once it is
-- revoked, while the chat stays. Organize sends no message of a marked chat
-- to its model.
ALTER TABLE croffle.sessions
    ADD COLUMN connected_app boolean NOT NULL DEFAULT false;

-- Chats made before: those of the connections there are, and, for ended
-- ones, those with a title the engine gives such a chat. A person may have
-- given another chat such a title; marking it too is harmless, since that
-- only keeps its messages from Organize's model.
UPDATE croffle.sessions s SET connected_app = true
WHERE s.title = 'MCP'
    OR s.title LIKE 'MCP · %'
    OR EXISTS (SELECT 1 FROM croffle.connect_grants g WHERE g.session_id = s.id);
