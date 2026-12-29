-- The messages of all chats by cursor: what the user wrote, finished replies
-- and imports. `POST /api/chat/search` (engine/src/chat/search.rs) reads them
-- newest first, also for the words the trigram indexes (0124, 0126) cannot
-- find, without passing over the streamed pieces and tool events between.
CREATE INDEX events_messages ON croffle.events (cursor)
    WHERE kind IN ('user', 'assistant', 'assistant_part',
        'import_user', 'import_assistant', 'import_user_part', 'import_assistant_part');
