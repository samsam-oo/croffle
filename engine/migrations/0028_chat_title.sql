-- AI-chosen chat titles (engine/src/chat/tree.rs). `auto_title` marks a
-- chat whose title the bot may still choose: a direct chat created through
-- POST /api/chat/tree with the "New chat" placeholder title. Only the first
-- AI turn of that chat may set the title, once, which clears the flag; a
-- manual rename clears it too, whatever the new title. Primary and group
-- chats never carry it.
--
-- Existing chats keep false, so no existing chat is ever renamed by a bot.
-- How a chat titled "New chat" is shown (the start of its first message)
-- does not depend on this column and is unchanged.
ALTER TABLE croffle.sessions
    ADD COLUMN auto_title boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT sessions_auto_title
        CHECK (NOT auto_title OR (NOT is_primary AND cardinality(members) = 0));
